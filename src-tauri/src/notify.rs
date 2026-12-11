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
use crate::rules::{self, MissionKind, Text};
use crate::texts::text;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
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

/// What a barter product gives: the item as the game shows it (None: not known), and how many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Got {
    pub item: Option<String>,
    pub amount: u32,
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
        /// As the game shows it (None: not known).
        item: Option<String>,
        facility: String,
        end: f64,
    },
    /// A facility's queue is done: its last work item, of count in all.
    AlteringAll {
        /// As the game shows it (None: not known).
        item: Option<String>,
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
        items: Vec<Got>,
    },
    Quest {
        /// As the game shows it (`rules::game_text`).
        title: Text,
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
    pub channels: Vec<Channel>,
    /// Until when it may still go out (`Planned::until`): a delivery that failed is tried again until then.
    pub until: f64,
    /// Where it could not be delivered (yet): tried again until `until`, then left so, and shown with it.
    pub failed: Vec<Channel>,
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
    for kind in [NoticeKind::Daily, NoticeKind::Weekly] {
        if let Some(lead) = rules.lead(kind) {
            missions(p, names, kind, lead, now, &mut out);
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
            };
            if let Some(lead) = all {
                out.push(Planned {
                    key: format!("alteringAll:{}:{:?}:{}", c.id, q.facility, last.end as i64),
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
                        c.id, q.facility, w.item, w.end as i64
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
/// The missions left unfinished before each character's next reset, told `lead` before it.
fn missions(
    p: &Progress,
    names: &GameNames,
    kind: NoticeKind,
    lead: f64,
    now: f64,
    out: &mut Vec<Planned>,
) {
    let (which, name) = if kind == NoticeKind::Daily {
        (MissionKind::Daily, "daily")
    } else {
        (MissionKind::Weekly, "weekly")
    };
    let period = which.period();
    let held = rules::memberships(p);
    for c in &p.characters {
        let (told, list) = which.of(c);
        let reset = rules::next_reset(told, period, now);
        // Only a character told of in this period: what is known of the others is of an earlier one.
        if reset <= 0.0 || c.updated < reset - period {
            continue;
        }
        let at = reset - lead;
        // Those open then, open to the account, and not done.
        let left = rules::mission_rows(list, names, held, at, false)
            .iter()
            .filter(|m| !m.locked && !m.done)
            .count() as u32;
        if left == 0 {
            continue;
        }
        let subject = if kind == NoticeKind::Daily {
            Subject::Daily { left, reset }
        } else {
            Subject::Weekly { left, reset }
        };
        out.push(Planned {
            key: format!("{name}:{}:{}", c.id, reset as i64),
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
    let tracked: HashSet<u32> = tracked.iter().copied().collect();
    let told = |c: &CharacterProgress| c.records.as_ref().is_some_and(|r| r.barter.is_some());
    let account = rules::latest_purchases(&p.characters);
    for c in p.characters.iter().filter(|c| told(c)) {
        let by_reset = rules::sold_out(names, &tracked, c, &account, false, now);
        push_restock(by_reset, &c.id, &c.name, out);
    }
    // The resets are the game's, the same for every character: those of the one told of last.
    if let Some(c) = p
        .characters
        .iter()
        .filter(|c| told(c))
        .max_by(|a, b| a.updated.total_cmp(&b.updated))
    {
        let by_reset = rules::sold_out(names, &tracked, c, &account, true, now);
        push_restock(by_reset, "", "", out);
    }
}

/// One notice per reset; `who` is the character's key and `name` its name, both empty for the account (no character's
/// key is empty: the account's notice key is its own).
fn push_restock(
    by_reset: HashMap<i64, Vec<&crate::game::BarterProduct>>,
    who: &str,
    name: &str,
    out: &mut Vec<Planned>,
) {
    for (reset, products) in by_reset {
        let mut items: Vec<Got> = products
            .iter()
            .map(|pr| Got {
                item: (!pr.item.is_empty()).then(|| pr.item.clone()),
                amount: pr.amount,
            })
            .collect();
        // The same item from two products is said once; two not known may be two items, so both are said.
        items.dedup_by(|a, b| a.item.is_some() && a == b);
        let at = reset as f64;
        out.push(Planned {
            key: format!("barter:{who}:{reset}"),
            at,
            until: at + LATE,
            character: name.to_string(),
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
            let title = rules::game_text(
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
                format!("quest:{}:{}:{}", c.id, q.instance, q.deadline as i64),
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
                format!("job:{}:{}:{}", c.id, j.quest, j.deadline as i64),
                rules::game_text(title, names),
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
    title: Text,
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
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
    /// Where it could not be delivered (being tried again, or given up).
    pub failed: Vec<Channel>,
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
    let key = match (d, h) {
        (0, 0) => "notice.duration.m",
        (0, _) if m > 0 => "notice.duration.hm",
        (0, _) => "notice.duration.h",
        _ if h > 0 => "notice.duration.dh",
        _ => "notice.duration.d",
    };
    let (d, h, m) = (d.to_string(), h.to_string(), m.to_string());
    text(lang, key, &[("d", &d), ("h", &h), ("m", &m)])
}

/// The items of a list, the first three named and the rest counted.
fn some_of(items: &[String], lang: Language) -> String {
    let sep = text(lang, "notice.list.separator", &[]);
    let shown = items.iter().take(3).cloned().collect::<Vec<_>>().join(&sep);
    match items.len().saturating_sub(3) {
        0 => shown,
        n => text(
            lang,
            "notice.list.more",
            &[("shown", &shown), ("n", &n.to_string())],
        ),
    }
}

/// A name the game gives, or the words for one not known.
fn named(name: &Option<String>, lang: Language) -> String {
    name.clone()
        .unwrap_or_else(|| text(lang, "common.nameUnknown", &[]))
}

/// Title and body of `s`, sent for `character` at `at`, in `lang` (`Auto` and `Region` must be resolved first).
/// The texts are `notice.…` in src/locales, and the few shared with the pages (tools/gen-rust-locales.mjs).
pub fn words(s: &Subject, character: &str, at: f64, lang: Language) -> (String, String) {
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
                text(
                    lang,
                    "notice.altering.place",
                    &[("who", who), ("facility", facility)],
                )
            };
            let item = named(item, lang);
            let item = [("item", item.as_str())];
            if soon {
                let left = duration(*end - at, lang);
                (
                    text(lang, "notice.altering.soon", &item),
                    text(
                        lang,
                        "notice.altering.soonBody",
                        &[("place", &place), ("left", &left)],
                    ),
                )
            } else {
                (text(lang, "notice.altering.done", &item), place)
            }
        }
        Subject::AlteringAll {
            item,
            facility,
            count,
            end,
        } => {
            let soon = *end - at >= 60.0;
            let item = named(item, lang);
            // The facility's name leads (the queue); without it, the last item stands for it.
            let what = if facility.is_empty() { &item } else { facility };
            let detail = text(
                lang,
                "notice.alteringAll.detail",
                &[("who", who), ("count", &count.to_string()), ("item", &item)],
            );
            if soon {
                let left = duration(*end - at, lang);
                (
                    text(lang, "notice.alteringAll.soon", &[("what", what)]),
                    text(
                        lang,
                        "notice.alteringAll.soonBody",
                        &[("detail", &detail), ("left", &left)],
                    ),
                )
            } else {
                (
                    text(lang, "notice.alteringAll.done", &[("what", what)]),
                    detail,
                )
            }
        }
        Subject::Daily { left, reset } | Subject::Weekly { left, reset } => {
            let title = if matches!(s, Subject::Daily { .. }) {
                "notice.daily.title"
            } else {
                "notice.weekly.title"
            };
            let when = duration(*reset - at, lang);
            (
                text(lang, title, &[]),
                text(
                    lang,
                    "notice.missions.body",
                    &[("who", who), ("left", &left.to_string()), ("when", &when)],
                ),
            )
        }
        Subject::Barter { items } => {
            let items: Vec<String> = items
                .iter()
                .map(|g| {
                    let name = named(&g.item, lang);
                    if g.amount > 1 {
                        text(
                            lang,
                            "common.countOf",
                            &[("name", &name), ("n", &g.amount.to_string())],
                        )
                    } else {
                        name
                    }
                })
                .collect();
            let list = some_of(&items, lang);
            // Limited per account: for whichever character is played.
            let who = if who.is_empty() {
                text(lang, "notice.barter.accountWide", &[])
            } else {
                who.to_string()
            };
            (
                text(lang, "notice.barter.title", &[]),
                text(
                    lang,
                    "notice.barter.body",
                    &[("who", &who), ("list", &list)],
                ),
            )
        }
        Subject::Quest {
            title,
            deadline,
            job,
        } => {
            let when = duration(*deadline - at, lang);
            (
                text(
                    lang,
                    if *job {
                        "notice.job.title"
                    } else {
                        "notice.quest.title"
                    },
                    &[(
                        "title",
                        &rules::plain(title, &text(lang, "notice.unknownWord", &[])),
                    )],
                ),
                text(lang, "notice.endsIn.body", &[("who", who), ("when", &when)]),
            )
        }
        Subject::Test => (
            text(lang, "notice.test.title", &[]),
            text(lang, "notice.test.body", &[]),
        ),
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
            failed: self.failed.clone(),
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
            failed: vec![],
        }
    }
}

/// What is kept between runs (`notify.json`, beside the characters' progress).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
    /// Deliveries that failed, to be tried again.
    pub retries: Vec<Retry>,
}

/// A delivery of a notice that failed on one channel, to be tried again (`Notifier::tick`) until the notice's `until`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retry {
    /// The notice's id (`Notice::id`).
    pub notice: u64,
    pub channel: Channel,
    /// What it did not reach on that channel (as its sink names them; one unnamed target for most).
    pub targets: Vec<String>,
    /// When to try next (Unix seconds).
    pub next: f64,
    /// Tries made so far.
    pub tries: u32,
    /// Why the last one failed (as the sink said).
    pub why: String,
}

/// How long to wait before trying a failed delivery again, after `tries` tries: doubling from a minute, at most half
/// an hour.
pub fn retry_after(tries: u32) -> f64 {
    (60.0 * 2f64.powi(tries.saturating_sub(1).min(10) as i32)).min(1800.0)
}

/// What became of one delivery to one sink.
#[derive(Clone, Debug, PartialEq)]
pub struct Undelivered {
    /// What it did not reach (as the sink names them).
    pub targets: Vec<String>,
    pub why: String,
}

impl Undelivered {
    /// A failure of a sink with one target.
    pub fn whole(why: impl std::fmt::Display) -> Self {
        Self {
            targets: vec![String::new()],
            why: why.to_string(),
        }
    }
}

/// A delivery to try now: a notice, a channel, and the targets left on it (`None`: all, a first try).
pub struct Attempt {
    pub notice: Notice,
    pub channel: Channel,
    pub targets: Option<Vec<String>>,
}

/// Why a failed delivery is tried no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
    /// Its notice's `until` is past.
    Late,
    /// Its notice is no longer listed (gone from the list, which keeps the last `LOG_MAX`).
    Unlisted,
}

/// What `Store::retries_due` found at a moment: the deliveries to try now, and those given up (no longer kept; the
/// caller logs them, with the store unlocked).
#[derive(Default)]
pub struct Due {
    pub attempts: Vec<Attempt>,
    pub given_up: Vec<(Retry, GaveUp)>,
}

impl Store {
    /// The notices of `plan` due at `now` and not sent yet, now kept in the list (their keys marked, so they are made
    /// once), going where `rules` say; `quiet`: in quiet hours. Each is then to be delivered (`attempts`), and what was
    /// not delivered is kept to be tried again (`delivered`).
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
                until: p.until,
                failed: vec![],
            });
        }
        self.log.extend(out.iter().cloned());
        let over = self.log.len().saturating_sub(LOG_MAX);
        self.log.drain(..over);
        out
    }

    /// The failed deliveries to try again at `now`; those past their notice's `until`, or whose notice is no longer
    /// listed, are given up: no longer kept, and returned to be logged (a listed notice keeps its channel as failed).
    pub fn retries_due(&mut self, now: f64) -> Due {
        let mut out = Due::default();
        let log = &self.log;
        self.retries.retain(|r| {
            let gave_up = match log.iter().find(|n| n.id == r.notice) {
                None => GaveUp::Unlisted,
                Some(n) if now >= n.until => GaveUp::Late,
                Some(n) => {
                    if r.next <= now {
                        out.attempts.push(Attempt {
                            notice: n.clone(),
                            channel: r.channel,
                            targets: Some(r.targets.clone()),
                        });
                    }
                    return true;
                }
            };
            out.given_up.push((r.clone(), gave_up));
            false
        });
        out
    }

    /// What became of a delivery (`Attempt`) at `now`: on failure it is kept to be tried again later and the notice is
    /// marked failed on that channel; on success what was kept of it goes, and the mark with it.
    pub fn delivered(
        &mut self,
        notice: u64,
        channel: Channel,
        got: Result<(), Undelivered>,
        now: f64,
    ) {
        let at = self
            .retries
            .iter()
            .position(|r| r.notice == notice && r.channel == channel);
        let Some(n) = self.log.iter_mut().find(|n| n.id == notice) else {
            return;
        };
        match got {
            Ok(()) => {
                if let Some(i) = at {
                    self.retries.remove(i);
                }
                n.failed.retain(|c| *c != channel);
            }
            Err(u) => {
                crate::log::warn(format_args!(
                    "notify: notice {notice} not delivered to {channel:?} ({}): {}",
                    u.targets.len(),
                    u.why
                ));
                if !n.failed.contains(&channel) {
                    n.failed.push(channel);
                }
                match at {
                    Some(i) => {
                        let r = &mut self.retries[i];
                        r.tries += 1;
                        r.next = now + retry_after(r.tries);
                        r.targets = u.targets;
                        r.why = u.why;
                    }
                    None => self.retries.push(Retry {
                        notice,
                        channel,
                        targets: u.targets,
                        next: now + retry_after(1),
                        tries: 1,
                        why: u.why,
                    }),
                }
            }
        }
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

/// Where notices go as they are sent: each sink serves one channel. The app's window and pages opened from other
/// devices (`InApp`, over the UI's events: `Channel::App`, and every notice for the bell's list) are one; others (the
/// desktop's own notifications, Web Push, an overlay) plug in here.
pub trait Sink: Send + Sync {
    /// The channel it delivers on.
    fn channel(&self) -> Channel;
    /// Deliver `n`, which was just sent (or failed here before: then only to `targets`, those not reached). `devices`
    /// are those known, each with its language and preferences (`language_of` gives the one to use); a sink that
    /// alerts leaves a `quiet` notice alone, and one not for its channel. Err: what was not reached, and why.
    fn deliver(
        &self,
        n: &Notice,
        devices: &HashMap<String, Device>,
        targets: Option<&[String]>,
    ) -> Result<(), Undelivered>;
}

/// The notifications' state in the running app.
pub struct Notifier {
    pub store: Mutex<Store>,
    path: PathBuf,
    /// What was kept could not be opened: it is not written over (what is sent this run is not kept).
    writable: bool,
    /// Written in the background, never while the store is locked (`fs::write_latest`).
    writing: crate::fs::Pending,
    sinks: Vec<Box<dyn Sink>>,
}

impl Notifier {
    /// What was kept at `path` (a file that does not read is set aside, one that does not open is left: see
    /// `fs::load_json`), sent to `sinks`.
    pub fn new(path: PathBuf, sinks: Vec<Box<dyn Sink>>, found: &crate::fs::Found) -> Self {
        let kept = crate::fs::load_json::<Store>("notify", &path, found);
        let writable = kept.writable();
        Self {
            store: Mutex::new(kept.or_default()),
            path,
            writable,
            writing: Default::default(),
            sinks,
        }
    }

    /// Hand a copy of `s` (taken with the store locked) to the background writer; a failure is logged. Not when what
    /// was kept could not be opened (it is left as it is: logged once, at start).
    fn save(&self, s: &Store) {
        if !self.writable {
            return;
        }
        match serde_json::to_vec(s) {
            Ok(b) => crate::fs::write_latest(&self.writing, &self.path, b, "notify"),
            Err(e) => crate::log::warn(format_args!("notify: {e}")),
        }
    }

    /// Look at `plan` at `now`: send what is due to every sink, and try again what failed before. Returns how many
    /// notices were sent new. Sinks are called with the store unlocked; what they did is kept after.
    pub fn tick(&self, plan: &[Planned], rules: &NotifyConfig, now: f64, quiet: bool) -> usize {
        let (fresh, again, given_up, devices) = {
            let mut s = self.store.lock();
            let had = s.since;
            let fresh = s.due(plan, rules, now, quiet);
            let Due { attempts, given_up } = s.retries_due(now);
            if !fresh.is_empty() || had != s.since || !given_up.is_empty() {
                self.save(&s);
            }
            (fresh, attempts, given_up, s.devices.clone())
        };
        for (r, why) in &given_up {
            crate::log::warn(format_args!(
                "notify: notice {} not delivered to {:?} after {} tries, given up ({why:?}): {}",
                r.notice, r.channel, r.tries, r.why
            ));
        }
        let mut done = vec![];
        for n in &fresh {
            for sink in &self.sinks {
                done.push((n.id, sink.channel(), sink.deliver(n, &devices, None)));
            }
        }
        for a in &again {
            for sink in self.sinks.iter().filter(|x| x.channel() == a.channel) {
                done.push((
                    a.notice.id,
                    a.channel,
                    sink.deliver(&a.notice, &devices, a.targets.as_deref()),
                ));
            }
        }
        if done.iter().any(|d| d.2.is_err()) || !again.is_empty() {
            let mut s = self.store.lock();
            for (id, channel, got) in done {
                s.delivered(id, channel, got, now);
            }
            self.save(&s);
        }
        fresh.len()
    }

    /// Show what a notice looks like where `channels` say, now: not kept, and not in the list. Err: the channels it
    /// could not be delivered on (logged).
    pub fn try_out(&self, channels: Vec<Channel>, now: f64) -> Result<(), Vec<Channel>> {
        let devices = self.store.lock().devices.clone();
        let n = Notice {
            id: 0,
            at: now,
            character: String::new(),
            subject: Subject::Test,
            quiet: false,
            channels,
            until: now,
            failed: vec![],
        };
        let mut failed = vec![];
        for sink in &self.sinks {
            if let Err(u) = sink.deliver(&n, &devices, None) {
                crate::log::warn(format_args!(
                    "notify: test not delivered to {:?}: {}",
                    sink.channel(),
                    u.why
                ));
                failed.push(sink.channel());
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed)
        }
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
            self.save(&s);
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
        AlteringItem, BarterCycle, BarterProduct, BarterScope, BarterShop, MissionEntry,
    };
    use crate::progress::{
        AlterStation, AlterStationState, AlterStationWork, AlteringQueueState, ArbeitBoardState,
        ArbeitJobState, BarterPurchaseState, MissionProgress, QuestState, Records,
    };
    use crate::rules::DAY;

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
            .insert(AlterStation::Metal, "金屬加工".into());
        n.missions.insert(
            1,
            MissionEntry {
                goal: 3,
                ..Default::default()
            },
        );
        n.missions.insert(
            2,
            MissionEntry {
                goal: 1,
                ..Default::default()
            },
        );
        n.missions.insert(
            3,
            MissionEntry {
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

    /// The character `name`, of the key `id(name)`.
    fn character(name: &str) -> CharacterProgress {
        CharacterProgress {
            id: id(name).into(),
            name: name.into(),
            updated: NOW - 100.0,
            daily_reset: NOW + 3600.0,
            weekly_reset: NOW + 3.0 * DAY,
            ..Default::default()
        }
    }

    /// The sample characters' keys: told apart by these, not by their names.
    fn id(name: &str) -> &'static str {
        match name {
            "甲" => "101",
            "乙" => "102",
            _ => "199",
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
    fn the_same_item_is_said_once_and_items_not_known_each() {
        let product = |key: u32, item: &str| BarterProduct {
            key,
            item: item.into(),
            amount: 1,
            ..Default::default()
        };
        let products = [
            product(1, "藥水"),
            product(2, "藥水"),
            product(3, ""),
            product(4, ""),
        ];
        let mut out = vec![];
        push_restock(
            HashMap::from([(1_800_000_000, products.iter().collect())]),
            "101",
            "甲",
            &mut out,
        );
        let unknown = Got {
            item: None,
            amount: 1,
        };
        assert_eq!(
            out[0].subject,
            Subject::Barter {
                items: vec![
                    Got {
                        item: Some("藥水".into()),
                        amount: 1
                    },
                    unknown.clone(),
                    unknown
                ]
            }
        );
    }

    #[test]
    fn a_name_the_game_does_not_give_is_said_as_unknown_not_as_its_key() {
        let barter = Subject::Barter {
            items: vec![
                Got {
                    item: None,
                    amount: 3,
                },
                Got {
                    item: Some("藥水".into()),
                    amount: 1,
                },
            ],
        };

        assert_eq!(
            words(&barter, "甲", NOW, Language::ZhTw).1,
            "甲：（名稱未知） ×3、藥水"
        );
        assert_eq!(
            words(&barter, "甲", NOW, Language::Ja).1,
            "甲：（名称不明） ×3、藥水"
        );
        assert_eq!(
            words(&barter, "甲", NOW, Language::En).1,
            "甲: (name unknown) ×3, 藥水"
        );
        let one = Subject::Altering {
            item: None,
            facility: String::new(),
            end: NOW,
        };
        assert_eq!(
            words(&one, "甲", NOW, Language::ZhTw).0,
            "加工完成：（名稱未知）"
        );
        let all = Subject::AlteringAll {
            item: None,
            facility: String::new(),
            count: 2,
            end: NOW,
        };
        let (title, body) = words(&all, "甲", NOW, Language::En);
        assert_eq!(title, "All processing done: (name unknown)");
        assert_eq!(body, "甲 · 2 in all, the last (name unknown)");
    }

    #[test]
    fn a_processing_job_is_told_when_it_is_done() {
        let altering = AlterStationState {
            queues: vec![AlteringQueueState {
                facility: AlterStation::Metal,
                works: vec![AlterStationWork {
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
        assert_eq!(keys(&plan), ["altering:101:Metal:5:1800000600"]);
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
                    altering: Some(AlterStationState {
                        queues: vec![AlteringQueueState {
                            facility: AlterStation::Metal,
                            works: ends
                                .iter()
                                .map(|e| AlterStationWork {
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
                "altering:101:Metal:5:1800000600",
                "altering:101:Metal:5:1800001200",
                "alteringAll:101:Metal:1800001800",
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
        assert_eq!(keys(&all), ["alteringAll:101:Metal:1800001800"]);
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
        assert_eq!(keys(&lone), ["alteringAll:101:Metal:1800000060"]);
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
            MissionProgress {
                key: 1,
                count: 1,
                rewarded: false,
            },
            MissionProgress {
                key: 2,
                count: 1,
                rewarded: true,
            },
            MissionProgress {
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
            ["barter:101:1800003600", "barter::1800003600"],
            "{barter:?}"
        );
        assert_eq!(barter[0].character, "甲");
        assert_eq!(barter[0].at, NOW + 3600.0);
        assert_eq!(
            barter[0].subject,
            Subject::Barter {
                items: vec![Got {
                    item: Some("藥水".into()),
                    amount: 1
                }]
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
                items: vec![Got {
                    item: Some("礦石".into()),
                    amount: 5
                }]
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
            ["quest:101:4:1800003600", "job:101:8:1800007200"]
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
        // A marker not known: the word for one, in the device's language.
        let unknown = Subject::Quest {
            title: rules::game_text("找%item,X%", &names()),
            deadline: NOW,
            job: false,
        };
        assert_eq!(
            words(&unknown, "甲", NOW, Language::ZhTw).0,
            "任務快結束：找（不明）"
        );
        assert_eq!(
            words(&unknown, "甲", NOW, Language::En).0,
            "Quest ending soon: 找(unknown)"
        );
    }

    #[test]
    fn two_characters_of_one_name_are_told_apart_by_their_keys() {
        let job = |deadline: f64| ArbeitJobState {
            quest: 8,
            title: "送信".into(),
            status: ArbeitStatus::Accepted,
            deadline,
            ..Default::default()
        };
        let with_job = |c: CharacterProgress| {
            with_records(
                c,
                Records {
                    arbeit: Some(ArbeitBoardState {
                        jobs: vec![job(NOW + 7200.0)],
                        renewed: 0.0,
                    }),
                    ..Default::default()
                },
            )
        };
        let a = with_job(character("甲"));
        // Another character (its own key) of the same name, with the same job due at the same time.
        let b = with_job(CharacterProgress {
            id: id("乙").into(),
            ..character("甲")
        });
        let p = Progress {
            characters: vec![a, b],
        };
        let plan = plan(&p, &names(), None, &NotifyConfig::default(), NOW);
        assert_eq!(
            keys(&plan),
            ["job:101:8:1800007200", "job:102:8:1800007200"],
            "one notice each, not one for the name"
        );
        let mut s = Store::default();
        let sent = s.due(
            &plan,
            &NotifyConfig::default(),
            NOW + 7200.0 - 1800.0,
            false,
        );
        assert_eq!(sent.len(), 2);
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
        std::fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(
            crate::fs::load_json::<Store>("notify", &path, &crate::fs::Found::default())
                .or_default(),
            s
        );
    }

    /// A sink of `channel` that keeps what it was given, and fails (to the target "x") while `fail` is set.
    struct Kept(
        std::sync::Arc<Mutex<Vec<Notice>>>,
        Channel,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    );

    impl Kept {
        fn new(kept: &std::sync::Arc<Mutex<Vec<Notice>>>) -> Self {
            Self(kept.clone(), Channel::App, Default::default())
        }
    }

    impl Sink for Kept {
        fn channel(&self) -> Channel {
            self.1
        }

        fn deliver(
            &self,
            n: &Notice,
            _devices: &HashMap<String, Device>,
            targets: Option<&[String]>,
        ) -> Result<(), Undelivered> {
            if self.2.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(Undelivered {
                    targets: vec!["x".into()],
                    why: format!("down (asked for {targets:?})"),
                });
            }
            self.0.lock().push(n.clone());
            Ok(())
        }
    }

    /// Wait for the background writer to have written `path` as `s` is now.
    fn written(path: &std::path::Path, s: &Store) -> Store {
        for _ in 0..200 {
            if let crate::fs::Kept::Read(got) =
                crate::fs::load_json::<Store>("notify", path, &crate::fs::Found::default())
                && got == *s
            {
                return got;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("not written");
    }

    #[test]
    fn a_failed_delivery_is_kept_shown_and_tried_again_until_its_time_is_past() {
        use std::sync::atomic::Ordering::SeqCst;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("notify.json");
        let kept = std::sync::Arc::new(Mutex::new(vec![]));
        let down = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let n = Notifier::new(
            path.clone(),
            vec![
                Box::new(Kept::new(&kept)),
                Box::new(Kept(kept.clone(), Channel::Push, down.clone())),
            ],
            &crate::fs::Found::default(),
        );
        let rules = NotifyConfig::default();
        let plan = vec![planned("a", NOW, NOW + 3600.0)];
        n.tick(&plan, &rules, NOW - 1.0, false);
        assert_eq!(n.tick(&plan, &rules, NOW, false), 1);
        // The window got it; the phone did not: marked, kept to try again, and in the list with the mark.
        assert_eq!(kept.lock().len(), 1);
        {
            let s = n.store.lock();
            assert_eq!(s.log[0].failed, [Channel::Push]);
            assert_eq!(s.retries.len(), 1);
            assert_eq!(s.retries[0].targets, ["x"]);
            assert_eq!(s.retries[0].next, NOW + retry_after(1));
            assert_eq!(s.log[0].shown(Language::En).failed, [Channel::Push]);
        }
        // Kept between runs, with what is to be tried again.
        let s = n.store.lock().clone();
        assert_eq!(written(&path, &s).retries.len(), 1);
        // Not before its time; then again, still failing: tried later still.
        n.tick(&plan, &rules, NOW + 30.0, false);
        assert_eq!(n.store.lock().retries[0].tries, 1);
        n.tick(&plan, &rules, NOW + 60.0, false);
        assert_eq!(n.store.lock().retries[0].tries, 2);
        assert_eq!(n.store.lock().retries[0].next, NOW + 60.0 + retry_after(2));
        // Back: delivered once (to the phone only), and the mark goes.
        down.store(false, SeqCst);
        n.tick(&plan, &rules, NOW + 60.0 + retry_after(2), false);
        assert_eq!(kept.lock().len(), 2);
        let s = n.store.lock().clone();
        assert!(s.retries.is_empty());
        assert!(s.log[0].failed.is_empty());
        assert_eq!(n.tick(&plan, &rules, NOW + 2000.0, false), 0);
        assert_eq!(kept.lock().len(), 2, "not again");
    }

    #[test]
    fn a_delivery_that_keeps_failing_is_given_up_at_its_time_and_stays_marked() {
        let tmp = tempfile::tempdir().unwrap();
        let kept = std::sync::Arc::new(Mutex::new(vec![]));
        let down = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let n = Notifier::new(
            tmp.path().join("notify.json"),
            vec![Box::new(Kept(kept.clone(), Channel::Native, down))],
            &crate::fs::Found::default(),
        );
        let rules = NotifyConfig::default();
        let plan = vec![planned("a", NOW, NOW + 100.0)];
        n.tick(&plan, &rules, NOW - 1.0, false);
        n.tick(&plan, &rules, NOW, false);
        assert_eq!(n.store.lock().retries.len(), 1);
        crate::log::take_logged();
        n.tick(&plan, &rules, NOW + 100.0, false);
        let s = n.store.lock();
        assert!(s.retries.is_empty(), "given up");
        assert_eq!(s.log[0].failed, [Channel::Native], "and shown so");
        assert_eq!(
            given_up_lines(),
            [
                "WARN notify: notice 1 not delivered to Native after 1 tries, given up (Late): down (asked for None)"
            ],
            "and logged"
        );
    }

    /// The lines logged on this thread saying a delivery was given up, taken.
    fn given_up_lines() -> Vec<String> {
        crate::log::take_logged()
            .into_iter()
            .filter(|l| l.contains("given up"))
            .collect()
    }

    #[test]
    fn a_retry_whose_notice_left_the_list_is_given_up_and_logged() {
        let tmp = tempfile::tempdir().unwrap();
        let kept = std::sync::Arc::new(Mutex::new(vec![]));
        let down = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let n = Notifier::new(
            tmp.path().join("notify.json"),
            vec![Box::new(Kept(kept.clone(), Channel::Native, down))],
            &crate::fs::Found::default(),
        );
        let rules = NotifyConfig::default();
        let first = vec![planned("first", NOW, NOW + 3600.0)];
        n.tick(&first, &rules, NOW - 1.0, false);
        n.tick(&first, &rules, NOW, false);
        assert_eq!(n.store.lock().retries[0].notice, 1, "kept to try again");
        // As many again before it is tried: it leaves the list, and is given up there and then.
        let more: Vec<_> = (0..LOG_MAX)
            .map(|i| planned(&format!("k{i}"), NOW + 1.0, NOW + 3600.0))
            .collect();
        crate::log::take_logged();
        n.tick(&more, &rules, NOW + 1.0, false);
        assert!(
            n.store.lock().log.iter().all(|x| x.id != 1),
            "the first left the list"
        );
        assert!(n.store.lock().retries.iter().all(|r| r.notice != 1));
        assert_eq!(
            given_up_lines(),
            [
                "WARN notify: notice 1 not delivered to Native after 1 tries, given up (Unlisted): down (asked for None)"
            ]
        );
    }

    #[test]
    fn a_retry_whose_notice_left_the_list_or_whose_time_is_past_is_given_up_and_said_so() {
        let mut s = Store::default();
        let rules = NotifyConfig::default();
        let plan: Vec<_> = (0..=LOG_MAX)
            .map(|i| planned(&format!("k{i}"), NOW + 1.0, NOW + 1000.0))
            .collect();
        assert!(s.due(&plan, &rules, NOW, false).is_empty());
        assert_eq!(s.due(&plan, &rules, NOW + 2.0, false).len(), LOG_MAX + 1);
        assert_eq!(s.log.len(), LOG_MAX);
        assert!(
            s.log.iter().all(|n| n.id != 1),
            "the first one left the list"
        );
        let retry = |notice| Retry {
            notice,
            channel: Channel::Push,
            targets: vec!["x".into()],
            next: NOW + 3.0,
            tries: 1,
            why: "down".into(),
        };
        s.retries = vec![retry(1), retry(2)];
        let due = s.retries_due(NOW + 3.0);
        assert_eq!(due.given_up, [(retry(1), GaveUp::Unlisted)]);
        assert_eq!(
            due.attempts.iter().map(|a| a.notice.id).collect::<Vec<_>>(),
            [2]
        );
        assert_eq!(s.retries, [retry(2)]);
        let due = s.retries_due(NOW + 1000.0);
        assert_eq!(due.given_up, [(retry(2), GaveUp::Late)]);
        assert!(due.attempts.is_empty());
        assert!(s.retries.is_empty());
    }

    #[test]
    fn a_kept_file_that_does_not_read_is_set_aside_and_one_that_does_not_open_is_not_written_over()
    {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("notify.json");
        std::fs::write(&path, b"{").unwrap();
        let n = Notifier::new(path.clone(), vec![], &crate::fs::Found::default());
        assert!(n.writable);
        assert_eq!(
            std::fs::read(tmp.path().join("notify.json.bad")).unwrap(),
            b"{"
        );
        // A folder in its place cannot be read as a file: left, and nothing written there.
        let dir = tmp.path().join("dir.json");
        std::fs::create_dir(&dir).unwrap();
        let n = Notifier::new(dir.clone(), vec![], &crate::fs::Found::default());
        assert!(!n.writable);
        // Not written even where it could be now (the folder gone, as a lock let go of): nothing is tried.
        std::fs::remove_dir(&dir).unwrap();
        let rules = NotifyConfig::default();
        n.tick(&[planned("a", NOW, NOW + 100.0)], &rules, NOW, false);
        // A write handed over is marked as going on before `tick` returns, and until it is done.
        while n.writing.lock().1 {
            std::thread::yield_now();
        }
        assert!(!dir.exists());
    }

    #[test]
    fn retries_wait_longer_each_time_up_to_half_an_hour() {
        assert_eq!(
            (1..=7).map(retry_after).collect::<Vec<_>>(),
            [60.0, 120.0, 240.0, 480.0, 960.0, 1800.0, 1800.0]
        );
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
        let altering = AlterStationState {
            queues: vec![AlteringQueueState {
                facility: AlterStation::Metal,
                works: vec![AlterStationWork {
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
            vec![Box::new(Kept::new(&kept))],
            &crate::fs::Found::default(),
        );
        let plan = plan(&p, &names(), None, &rules, NOW);
        n.tick(&plan, &rules, NOW - 1.0, false);
        assert_eq!(n.tick(&plan, &rules, NOW + 600.0, false), 1);
        assert_eq!(kept.lock()[0].channels, [App, Native]);
        // A try goes where asked, and is not kept.
        assert_eq!(n.try_out(vec![Native], NOW), Ok(()));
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
