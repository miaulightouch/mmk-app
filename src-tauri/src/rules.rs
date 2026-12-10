//! The game's rules for how our characters' progress stands at a moment: when missions and shops start over, which
//! missions count, what is left to buy, where a quest or a part-time job is, and the game's texts with their markers
//! filled in. The one place these rules are written: the notices (notify.rs) and the pages (the `progress_now`
//! command, which the pages show as it is) both use them.

use crate::game::{BarterCycle, BarterProduct, BarterScope, BarterShop, GameNames};
use crate::progress::{
    ArbeitStatus, BarterPurchaseState, CharacterProgress, MembershipState, MissionProgress,
    Progress, QuestKind, QuestState, QuestStatus, Records,
};
use mmk_proto::v1::QuestWordKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const DAY: f64 = 86_400.0;
pub const WEEK: f64 = 7.0 * DAY;

/// The reset after `now` that `told` (one of the character's, past or coming) leads to, resets coming `period`
/// apart; 0 when not known.
pub fn next_reset(told: f64, period: f64, now: f64) -> f64 {
    if told <= 0.0 {
        return 0.0;
    }
    if told > now {
        told
    } else {
        told + ((now - told + 1.0) / period).ceil() * period
    }
}

// ---- The game's texts ----

/// A piece of a game text as shown: text, or a marker of the game's that is not known (its kind, as the text has
/// it): the page and the notices put their own word for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Piece {
    Text(String),
    Unknown(String),
}

/// A game text as shown, in pieces (`Piece`).
pub type Text = Vec<Piece>;

/// The text of `pieces` with each unknown marker as `unknown`.
pub fn plain(pieces: &[Piece], unknown: &str) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => t.as_str(),
            Piece::Unknown(_) => unknown,
        })
        .collect()
}

/// The text of `pieces` if every marker in it is known.
pub fn whole(pieces: &[Piece]) -> Option<String> {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => Some(t.as_str()),
            Piece::Unknown(_) => None,
        })
        .collect()
}

/// The kinds of the markers left unknown in `pieces`, counted into `into`.
pub fn count_unknown(pieces: &[Piece], into: &mut BTreeMap<String, u32>) {
    for p in pieces {
        if let Piece::Unknown(k) = p {
            *into.entry(k.clone()).or_default() += 1;
        }
    }
}

/// An NPC's name as the game shows it, by its internal name. A name the client lists only as variants
/// (`Duncan_Male`, `Duncan_Female` for `Duncan`) is theirs when every variant is shown alike; when they differ, which
/// one the game means is not known, so none is taken.
pub fn npc_name<'a>(names: &'a GameNames, internal: &str) -> Option<&'a str> {
    if let Some(n) = names.npcs.get(internal) {
        return Some(n.as_str());
    }
    let prefix = format!("{internal}_");
    let shown: HashSet<&str> = names
        .npcs
        .iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .map(|(_, v)| v.as_str())
        .collect();
    match shown.len() {
        1 => shown.into_iter().next(),
        _ => None,
    }
}

/// A text of the game as shown: its `<…>` tags taken out, `\n` (as the client writes it) a line break, and its markers
/// (`%kind,args%` or `$kind,args$`) filled in: an NPC's with its name (`npc_name`), a rune's tier as the client's
/// format (`★{0}`), a town's or a quest item's with the word the client names it
/// (`GameNames::quest_words`, which may hold markers of their own), one with no kind with its word. Any other is left
/// unknown.
pub fn game_text(s: &str, names: &GameNames) -> Text {
    text_at(s, names, 0)
}

fn text_at(s: &str, names: &GameNames, depth: u32) -> Text {
    let mut out: Text = vec![];
    let mut push = |p: Piece| match (out.last_mut(), p) {
        (_, Piece::Text(t)) if t.is_empty() => {}
        (Some(Piece::Text(last)), Piece::Text(t)) => last.push_str(&t),
        (_, p) => out.push(p),
    };
    let s = untagged(s).replace("\\n", "\n");
    let mut rest = s.as_str();
    // A marker opens with `%` or `$` and closes with either; one not closed is text as it is.
    while let Some(open) = rest.find(['%', '$']) {
        push(Piece::Text(rest[..open].to_string()));
        let after = &rest[open + 1..];
        let Some(close) = after.find(['%', '$']) else {
            push(Piece::Text(rest[open..].to_string()));
            rest = "";
            break;
        };
        for p in fill_marker(&after[..close], names, depth) {
            push(p);
        }
        rest = &after[close + 1..];
    }
    push(Piece::Text(rest.to_string()));
    trim(out)
}

/// `s` without its `<…>` tags (`<color=…>`, `<custom=…/>`); a `<` never closed is text.
fn untagged(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        out.push_str(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// `t` without white space at its ends.
fn trim(mut t: Text) -> Text {
    if let Some(Piece::Text(s)) = t.first_mut() {
        *s = s.trim_start().to_string();
    }
    if let Some(Piece::Text(s)) = t.last_mut() {
        *s = s.trim_end().to_string();
    }
    t.retain(|p| !matches!(p, Piece::Text(s) if s.is_empty()));
    t
}

/// Of a marker's arguments, the one naming its word.
type NamingArg = fn(&[&str]) -> String;

/// How a marker of `kind` is written in the game's text (`%<marker>,args%`), and which of its arguments names its word:
/// every kind is matched here, so a kind added to the contract does not build until it is.
fn quest_marker(kind: QuestWordKind) -> Option<(&'static str, NamingArg)> {
    let all = |args: &[&str]| args.join(",");
    let last = |args: &[&str]| args.last().copied().unwrap_or_default().to_string();
    match kind {
        QuestWordKind::Unspecified => None,
        QuestWordKind::World => Some(("world", all)),
        // A quest item: its quest's name comes first.
        QuestWordKind::FakeItem => Some(("fakeitem", last)),
        QuestWordKind::Item => Some(("item", all)),
    }
}

/// The kind whose markers are written `marker` (`quest_marker`), of all the contract's kinds.
fn quest_word_kind(marker: &str) -> Option<(QuestWordKind, NamingArg)> {
    (1..)
        .map_while(|i| QuestWordKind::try_from(i).ok())
        .find_map(|k| {
            quest_marker(k)
                .filter(|(m, _)| *m == marker)
                .map(|(_, arg)| (k, arg))
        })
}

/// A marker filled in: an NPC's with its name, a rune's tier as the client's format, one whose word
/// `GameNames::quest_words` holds (by `quest_word_kind`) with it.
fn fill_marker(m: &str, names: &GameNames, depth: u32) -> Text {
    let unknown = |k: &str| vec![Piece::Unknown(k.to_string())];
    if !m.contains(',') {
        let w = m.trim();
        return if w.is_empty() {
            unknown("")
        } else {
            vec![Piece::Text(w.to_string())]
        };
    }
    let parts: Vec<&str> = m.split(',').map(str::trim).collect();
    let kind = parts[0].to_lowercase();
    let args = &parts[1..];
    match kind.as_str() {
        "npc" => args
            .first()
            .and_then(|n| npc_name(names, n))
            .map_or_else(|| unknown(&kind), |n| vec![Piece::Text(n.to_string())]),
        "runetier" => vec![Piece::Text(format!(
            "★{}",
            args.last().copied().unwrap_or_default()
        ))],
        _ => match quest_word_kind(&kind)
            .and_then(|(k, arg)| names.quest_words.get(&(k, arg(args))))
        {
            // A word can hold a marker of its own (a rune's tier), twice at most.
            Some(w) if depth < 2 => text_at(w, names, depth + 1),
            Some(w) => vec![Piece::Text(w.clone())],
            None => unknown(&kind),
        },
    }
}

/// What the rules could not work out this run, so each is logged once, not on every look: the kinds of marker left
/// unknown (with how many there were when first seen: a new kind of marker, or a word the game data lacks), and the
/// missions whose goal the game data does not give.
#[derive(Debug, Default)]
pub struct Drift {
    logged: HashSet<String>,
    missions: HashSet<u32>,
}

impl Drift {
    /// The kinds of `unknown` not logged yet, with their counts, now taken as logged: the caller logs them (after
    /// letting go of any lock this is behind).
    pub fn new_kinds(&mut self, unknown: &BTreeMap<String, u32>) -> Vec<(String, u32)> {
        unknown
            .iter()
            .filter(|(k, _)| self.logged.insert((*k).clone()))
            .map(|(k, n)| (k.clone(), *n))
            .collect()
    }

    /// The missions of `unknown` not logged yet, now taken as logged.
    pub fn new_missions(&mut self, unknown: &BTreeSet<u32>) -> Vec<u32> {
        unknown
            .iter()
            .copied()
            .filter(|k| self.missions.insert(*k))
            .collect()
    }
}

// ---- Daily and weekly missions ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum MissionKind {
    Daily,
    Weekly,
}

impl MissionKind {
    pub fn period(self) -> f64 {
        match self {
            Self::Daily => DAY,
            Self::Weekly => WEEK,
        }
    }

    /// The reset `c` was told of for this kind, and its missions as told.
    pub fn of(self, c: &CharacterProgress) -> (f64, &[MissionProgress]) {
        match self {
            Self::Daily => (c.daily_reset, &c.daily),
            Self::Weekly => (c.weekly_reset, &c.weekly),
        }
    }
}

/// A mission as it stands.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MissionRow {
    pub key: u32,
    /// As far as it goes this period (0 once started over, till told again), up to its goal.
    pub count: u32,
    /// The count it takes (`MissionEntry.goal`); None when the game data does not give it (no such mission, or a goal
    /// of 0): not made up.
    pub goal: Option<u32>,
    /// Reached its goal (false while the goal is not known).
    pub done: bool,
    /// Its reward was taken (this period).
    pub rewarded: bool,
    /// The membership it needs (`MissionEntry.membership`; 0: none).
    pub membership: u32,
    /// It needs a membership the account does not hold then (false while the account's are not known).
    pub locked: bool,
}

/// A character's missions of one kind as they stand.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MissionList {
    /// The missions open then (the game shows only those), in the order told.
    pub rows: Vec<MissionRow>,
    /// When they start over next (Unix seconds; 0: not known).
    pub reset: f64,
    /// Started over since last told: counts are the new period's, not told yet.
    pub stale: bool,
}

/// The account's memberships as last told by any of its characters (they are the account's); None if none told them.
pub fn memberships(p: &Progress) -> Option<&[MembershipState]> {
    p.characters
        .iter()
        .filter_map(|c| c.records.as_ref())
        .max_by(|a, b| a.updated.total_cmp(&b.updated))
        .map(|r| r.memberships.as_slice())
}

/// The missions of `list` open at `at`, as they stand then, the account holding `held` (None: not known); `fresh`:
/// none of the period they were told of (started over since, nothing counted or taken yet).
pub fn mission_rows(
    list: &[MissionProgress],
    names: &GameNames,
    held: Option<&[MembershipState]>,
    at: f64,
    fresh: bool,
) -> Vec<MissionRow> {
    list.iter()
        .filter_map(|m| {
            let n = names.missions.get(&m.key);
            // A mission not open then (one taking another's place) the game does not show, though the server tells
            // of it.
            let open =
                n.is_none_or(|n| (n.start <= 0.0 || n.start <= at) && (n.end <= 0.0 || at < n.end));
            if !open {
                return None;
            }
            let goal = n.map(|n| n.goal).filter(|g| *g > 0);
            let count = match (fresh, goal) {
                (true, _) => 0,
                (false, Some(g)) => m.count.min(g),
                (false, None) => m.count,
            };
            let membership = n.map_or(0, |n| n.membership);
            Some(MissionRow {
                key: m.key,
                count,
                goal,
                done: goal.is_some_and(|g| count >= g),
                rewarded: !fresh && m.rewarded,
                membership,
                locked: membership != 0
                    && held
                        .is_some_and(|h| !h.iter().any(|x| x.key == membership && x.expire > at)),
            })
        })
        .collect()
}

/// `c`'s missions of `kind` as they stand at `at`, the account holding `held` (None: not known).
pub fn missions(
    c: &CharacterProgress,
    kind: MissionKind,
    names: &GameNames,
    held: Option<&[MembershipState]>,
    at: f64,
) -> MissionList {
    let (told, list) = kind.of(c);
    let stale = told > 0.0 && at >= told;
    MissionList {
        rows: mission_rows(list, names, held, at, stale),
        reset: next_reset(told, kind.period(), at),
        stale,
    }
}

// ---- Barter shops ----

/// What is left of a product in its shop's cycle.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProductLeft {
    /// `BarterProduct.key`.
    pub key: u32,
    /// Times it can still be bought this cycle: 1 when it has no limit (nothing to count); None when the shop's cycle
    /// is not known (a purchase cannot be told to be of this cycle or an earlier one).
    pub left: Option<u32>,
}

/// A shop's products on sale at a moment, with what is left of each.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ShopStock {
    /// `BarterShop.key`.
    pub shop: u32,
    /// Its products on sale then, in the shop's order.
    pub rows: Vec<ProductLeft>,
    /// When the cycle ends (Unix seconds; 0: not known).
    pub reset: f64,
}

/// The latest purchase of each product among `chars` (a product limited per account: each character is told them
/// all, but only at its login, so the one that bought last knows best), as (when, times in the cycle it was in).
pub fn latest_purchases<'a>(
    chars: impl IntoIterator<Item = &'a CharacterProgress>,
) -> HashMap<u32, (f64, u32)> {
    let mut latest: HashMap<u32, (f64, u32)> = HashMap::new();
    for b in chars
        .into_iter()
        .filter_map(|c| c.records.as_ref().and_then(|r| r.barter.as_ref()))
        .flatten()
    {
        let e = latest.entry(b.product).or_insert((b.last_buy, b.count));
        if b.last_buy > e.0 || (b.last_buy == e.0 && b.count > e.1) {
            *e = (b.last_buy, b.count);
        }
    }
    latest
}

/// What `c` bought, by product: (when last, times in the cycle that was in).
pub fn own_purchases(c: &CharacterProgress) -> HashMap<u32, (f64, u32)> {
    c.records
        .as_ref()
        .and_then(|r| r.barter.as_ref())
        .map(|b| {
            b.iter()
                .map(|x: &BarterPurchaseState| (x.product, (x.last_buy, x.count)))
                .collect()
        })
        .unwrap_or_default()
}

/// The cycle of `shop` for `c` at `at`: when it ends and how long it is (its start is the end less that), as the
/// character's missions' resets (the shops' own are not known to be the same: INFERRED); None when not known.
pub fn cycle(shop: &BarterShop, c: &CharacterProgress, at: f64) -> Option<(f64, f64)> {
    let (told, period) = match shop.cycle {
        BarterCycle::Daily => (c.daily_reset, DAY),
        BarterCycle::Weekly => (c.weekly_reset, WEEK),
        BarterCycle::Unknown => return None,
    };
    let reset = next_reset(told, period, at);
    (reset > 0.0).then_some((reset, period))
}

/// Whether `pr` is on sale at `at`.
pub fn on_sale(pr: &BarterProduct, at: f64) -> bool {
    !(pr.start > 0.0 && pr.start > at) && !(pr.end > 0.0 && pr.end <= at)
}

/// Times `pr` can still be bought in the cycle ending `reset`, of `period`, last bought as `last`: a purchase from
/// before this cycle counts for nothing (the game does not zero them). One with no limit: 1.
pub fn left(pr: &BarterProduct, last: Option<(f64, u32)>, reset: f64, period: f64) -> u32 {
    if pr.limit == 0 {
        return 1;
    }
    let used = last
        .filter(|(at, _)| *at >= reset - period)
        .map_or(0, |(_, n)| n);
    pr.limit.saturating_sub(used)
}

/// The last purchase of `pr` that counts for a character: its own (`own`), or the account's latest (`account`) for
/// one limited per account.
pub fn last_of(
    pr: &BarterProduct,
    own: &HashMap<u32, (f64, u32)>,
    account: &HashMap<u32, (f64, u32)>,
) -> Option<(f64, u32)> {
    if pr.scope == BarterScope::Account {
        account.get(&pr.key).copied()
    } else {
        own.get(&pr.key).copied()
    }
}

/// Every shop's products on sale at `at`, with what is left of each for `c`; `account`: the account's latest
/// purchases (`latest_purchases`). Shops with none on sale are left out.
pub fn shop_stocks(
    c: &CharacterProgress,
    account: &HashMap<u32, (f64, u32)>,
    names: &GameNames,
    at: f64,
) -> Vec<ShopStock> {
    let own = own_purchases(c);
    names
        .barter_shops
        .iter()
        .filter_map(|shop| {
            let cycle = cycle(shop, c, at);
            let rows: Vec<ProductLeft> = shop
                .products
                .iter()
                .filter(|p| on_sale(p, at))
                .map(|p| ProductLeft {
                    key: p.key,
                    left: if p.limit == 0 {
                        Some(1)
                    } else {
                        cycle.map(|(reset, period)| {
                            left(p, last_of(p, &own, account), reset, period)
                        })
                    },
                })
                .collect();
            (!rows.is_empty()).then_some(ShopStock {
                shop: shop.key,
                rows,
                reset: cycle.map_or(0.0, |(reset, _)| reset),
            })
        })
        .collect()
}

/// The products of `tracked` limited per character (`account_wide`: per account) sold out in the cycle running at
/// `now` for `c` and on sale again at its reset, by that reset; `account`: the account's latest purchases. Shops
/// whose cycle is not known are left out. Each as `BarterProduct`.
pub fn sold_out<'a>(
    names: &'a GameNames,
    tracked: &HashSet<u32>,
    c: &CharacterProgress,
    account: &HashMap<u32, (f64, u32)>,
    account_wide: bool,
    now: f64,
) -> HashMap<i64, Vec<&'a BarterProduct>> {
    let own = own_purchases(c);
    let mut by_reset: HashMap<i64, Vec<&BarterProduct>> = HashMap::new();
    for shop in &names.barter_shops {
        let Some((reset, period)) = cycle(shop, c, now) else {
            continue;
        };
        for pr in shop.products.iter().filter(|x| {
            tracked.contains(&x.key)
                && x.limit > 0
                && (x.scope == BarterScope::Account) == account_wide
                && on_sale(x, reset)
        }) {
            if left(pr, last_of(pr, &own, account), reset, period) == 0 {
                by_reset.entry(reset as i64).or_default().push(pr);
            }
        }
    }
    by_reset
}

// ---- Quests and part-time jobs ----

/// Where a quest or a job is: `ready` (every objective met, not yet finished) is ours: the client's log has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum QuestPhase {
    Open,
    Accepted,
    Ready,
    Done,
}

/// The quest log's own filters by a side quest's category, as the client's (`Epic`, `Character`, `Guide`, `Repeat`,
/// any other `etc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum QuestFilter {
    Epic,
    Character,
    Guide,
    Repeat,
    Etc,
}

impl QuestFilter {
    fn of_category(c: &str) -> Self {
        match c {
            "Epic" => Self::Epic,
            "Character" => Self::Character,
            "Guide" => Self::Guide,
            "Repeat" => Self::Repeat,
            _ => Self::Etc,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveRow {
    pub text: Text,
    pub count: i64,
    /// What it takes (0: not known).
    pub goal: i64,
    pub done: bool,
}

/// A quest of the log as it stands.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct QuestRow {
    pub quest: u64,
    pub instance: u64,
    pub kind: QuestKind,
    pub status: QuestStatus,
    pub phase: QuestPhase,
    pub title: Text,
    pub description: Text,
    /// Who gives it, as the game shows it (empty: not known).
    pub npc: String,
    pub step_title: Text,
    pub objectives: Vec<ObjectiveRow>,
    /// Its giver's portrait (`IconKind::Npc`; empty: none).
    pub icon: String,
    /// When it must be done by (Unix seconds; 0: no limit or not accepted).
    pub deadline: f64,
    /// Past its deadline at the moment asked, still in progress.
    pub expired: bool,
    pub repeatable: bool,
    pub rewarded: bool,
    /// The filter it falls under; none for one that is not a side quest.
    pub filter: Option<QuestFilter>,
}

/// Where a quest is: its objectives all met but it not yet done is ready to be finished (INFERRED from the counts:
/// the game tells no such state).
fn phase(q: &QuestState) -> QuestPhase {
    match q.status {
        QuestStatus::Open => QuestPhase::Open,
        QuestStatus::Done => QuestPhase::Done,
        QuestStatus::Accepted
            if !q.objectives.is_empty()
                && q.objectives.iter().all(|o| o.goal > 0 && o.count >= o.goal) =>
        {
            QuestPhase::Ready
        }
        QuestStatus::Accepted => QuestPhase::Accepted,
    }
}

/// The quests of `r` as they stand at `at` (None: the log not told yet).
pub fn quests(r: &Records, names: &GameNames, at: f64) -> Option<Vec<QuestRow>> {
    let text = |s: &str| game_text(s, names);
    Some(
        r.quests
            .as_ref()?
            .iter()
            .map(|q| QuestRow {
                quest: q.quest,
                instance: q.instance,
                kind: q.kind,
                status: q.status,
                phase: phase(q),
                title: text(&q.title),
                description: text(&q.description),
                npc: npc_name(names, &q.npc).unwrap_or_default().to_string(),
                step_title: text(&q.step_title),
                objectives: q
                    .objectives
                    .iter()
                    .map(|o| ObjectiveRow {
                        text: text(&o.text),
                        count: o.count,
                        goal: o.goal,
                        done: o.goal > 0 && o.count >= o.goal,
                    })
                    .collect(),
                icon: q.npc_icon.clone(),
                deadline: q.deadline,
                expired: q.deadline > 0.0 && at >= q.deadline && q.status == QuestStatus::Accepted,
                repeatable: q.repeatable,
                rewarded: q.rewarded,
                filter: names
                    .quest_categories
                    .get(&q.name)
                    .map(|c| QuestFilter::of_category(c)),
            })
            .collect(),
    )
}

/// A part-time job on the board as it stands.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ArbeitRow {
    pub quest: u64,
    pub title: Text,
    /// Who gives it, as the game shows it (empty: not known).
    pub npc: String,
    /// Its giver's portrait (`IconKind::Npc`; empty: none).
    pub npc_icon: String,
    /// Where it is, as the game's job list says (empty: not known).
    pub place: String,
    /// The place the job board counts its distance to, by the name places are kept by (`PlaceBook.spots`): its giver's
    /// internal name (a scouting job's too, not the moon gate its title names: its 305 m on 12-09 fit only its giver).
    /// Empty for a job of given weekdays: the board counts those to where it is done (Lassar's on 12-10: 90 m to the
    /// dungeon's entrance, 40 m to her), which no table gives.
    pub spot: String,
    /// What it is about, as the game shows it (empty for some).
    pub reward: String,
    pub kind: crate::game::ArbeitKind,
    pub difficulty: crate::game::PartTimeLevel,
    pub status: ArbeitStatus,
    pub rewarded: bool,
    /// When it must be done by (Unix seconds; 0: no limit or not accepted).
    pub deadline: f64,
    /// Past its deadline at the moment asked, still taken.
    pub expired: bool,
}

/// The job board as it stands.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ArbeitBoard {
    /// Taken first, then open, then done (each in the board's order).
    pub rows: Vec<ArbeitRow>,
    pub done: u32,
    /// When it is renewed next (Unix seconds; 0: not known).
    pub next: f64,
    /// Renewed since it was told: what is here is of the board before.
    pub stale: bool,
}

/// The job board of `r` as it stands at `at` (None: not told yet).
pub fn arbeit(r: &Records, names: &GameNames, at: f64) -> Option<ArbeitBoard> {
    let b = r.arbeit.as_ref()?;
    let order = |s: ArbeitStatus| match s {
        ArbeitStatus::Accepted => 0,
        ArbeitStatus::Open => 1,
        ArbeitStatus::Done => 2,
    };
    let mut rows: Vec<ArbeitRow> = b
        .jobs
        .iter()
        .map(|j| {
            let info = names.arbeits.get(&j.quest);
            let title = info
                .map(|i| i.title.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(&j.title);
            let kind = info.map(|i| i.kind).unwrap_or_default();
            ArbeitRow {
                quest: j.quest,
                title: game_text(title, names),
                npc: npc_name(names, &j.npc)
                    .map(str::to_string)
                    .or_else(|| info.map(|i| i.npc.clone()))
                    .unwrap_or_default(),
                npc_icon: j.npc_icon.clone(),
                place: info.map(|i| i.place.clone()).unwrap_or_default(),
                spot: match kind {
                    crate::game::ArbeitKind::DayOfWeek => String::new(),
                    _ => j.npc.clone(),
                },
                reward: info.map(|i| i.reward.clone()).unwrap_or_default(),
                kind,
                difficulty: info.map(|i| i.difficulty).unwrap_or_default(),
                status: j.status,
                rewarded: j.rewarded,
                deadline: j.deadline,
                expired: j.deadline > 0.0 && at >= j.deadline && j.status == ArbeitStatus::Accepted,
            }
        })
        .collect();
    rows.sort_by_key(|x| order(x.status));
    let next = if b.renewed > 0.0 && names.arbeit_renew_minutes > 0 {
        b.renewed + f64::from(names.arbeit_renew_minutes) * 60.0
    } else {
        0.0
    };
    Some(ArbeitBoard {
        done: rows
            .iter()
            .filter(|x| x.status == ArbeitStatus::Done)
            .count() as u32,
        rows,
        next,
        stale: next > 0.0 && at >= next,
    })
}

// ---- All of it, for the pages ----

/// How a character's progress stands at a moment.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CharacterNow {
    /// `CharacterProgress.id`.
    pub id: String,
    pub daily: MissionList,
    pub weekly: MissionList,
    /// The quest log, once told.
    pub quests: Option<Vec<QuestRow>>,
    /// The job board, once told.
    pub arbeit: Option<ArbeitBoard>,
    /// Every barter shop's products on sale, with what is left (the page shows those followed).
    pub shops: Vec<ShopStock>,
}

/// How every character's progress stands at a moment (`progress_now`), as the pages show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProgressNow {
    /// The moment (Unix seconds).
    pub at: f64,
    /// In the order of `Progress.characters`.
    pub characters: Vec<CharacterNow>,
    /// The account's memberships (None: not told).
    pub memberships: Option<Vec<MembershipState>>,
    /// The game's markers left unknown in the texts, by kind: how many (a new kind of marker, or a word the game
    /// data lacks).
    pub unknown_markers: BTreeMap<String, u32>,
    /// The missions open whose goal the game data does not give, by key.
    pub unknown_missions: BTreeSet<u32>,
}

/// How `p` stands at `at` (Unix seconds), with the game's names.
pub fn progress_now(p: &Progress, names: &GameNames, at: f64) -> ProgressNow {
    let held = memberships(p);
    let account = latest_purchases(&p.characters);
    let mut unknown_markers = BTreeMap::new();
    let mut unknown_missions = BTreeSet::new();
    let characters = p
        .characters
        .iter()
        .map(|c| {
            let quests = c.records.as_ref().and_then(|r| quests(r, names, at));
            let arbeit = c.records.as_ref().and_then(|r| arbeit(r, names, at));
            for q in quests.iter().flatten() {
                for t in [&q.title, &q.description, &q.step_title] {
                    count_unknown(t, &mut unknown_markers);
                }
                for o in &q.objectives {
                    count_unknown(&o.text, &mut unknown_markers);
                }
            }
            for j in arbeit.iter().flat_map(|b| &b.rows) {
                count_unknown(&j.title, &mut unknown_markers);
            }
            let daily = missions(c, MissionKind::Daily, names, held, at);
            let weekly = missions(c, MissionKind::Weekly, names, held, at);
            for m in daily.rows.iter().chain(&weekly.rows) {
                if m.goal.is_none() {
                    unknown_missions.insert(m.key);
                }
            }
            CharacterNow {
                id: c.id.clone(),
                daily,
                weekly,
                quests,
                arbeit,
                shops: shop_stocks(c, &account, names, at),
            }
        })
        .collect();
    ProgressNow {
        at,
        characters,
        memberships: held.map(<[MembershipState]>::to_vec),
        unknown_markers,
        unknown_missions,
    }
}

/// `names` with the game's markers in item and money names filled in (a rune's tier, a word the client names): what
/// the pages show of them. A name with a marker not known is left empty (the page shows its own label then); the
/// markers left unknown are counted by kind, as `ProgressNow.unknown_markers`.
pub fn shown_names(mut names: GameNames) -> (GameNames, BTreeMap<String, u32>) {
    let unknown = std::cell::RefCell::new(BTreeMap::new());
    let fill = |s: &str, n: &GameNames| {
        let t = game_text(s, n);
        count_unknown(&t, &mut unknown.borrow_mut());
        whole(&t).unwrap_or_default()
    };
    let items: Vec<(u32, String)> = names
        .items
        .iter()
        .map(|(k, v)| (*k, fill(&v.name, &names)))
        .collect();
    let moneys: Vec<(u32, String)> = names
        .moneys
        .iter()
        .map(|(k, v)| (*k, fill(&v.name, &names)))
        .collect();
    for (k, n) in items {
        if let Some(v) = names.items.get_mut(&k) {
            v.name = n;
        }
    }
    for (k, n) in moneys {
        if let Some(v) = names.moneys.get_mut(&k) {
            v.name = n;
        }
    }
    (names, unknown.into_inner())
}

/// The dev server's and the e2e tests' `progress_now` (src/dev/fixture.ts): what these rules make of the sample
/// progress (src/dev/progress.ts) at a fixed moment, written to src/dev/progress-now.json from the sample as
/// src/dev/rules-input.json holds it (`npm run fixture:rules`), so the fake backend shows what the app would and holds
/// no copy of the rules. A test fails when either file is out of date.
#[cfg(test)]
mod fixture {
    use super::*;
    use crate::game::{ArbeitInfo, BarterShop, MissionEntry};
    use std::path::PathBuf;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Names {
        missions: HashMap<u32, MissionEntry>,
        barter_shops: Vec<BarterShop>,
        npcs: HashMap<String, String>,
        quest_categories: HashMap<String, String>,
        arbeits: HashMap<u64, ArbeitInfo>,
        arbeit_renew_minutes: u32,
    }

    #[derive(Deserialize)]
    struct Input {
        at: f64,
        /// The samples by name (`SampleKind` in src/dev/progress.ts).
        progress: BTreeMap<String, Progress>,
        names: Names,
    }

    fn dev(file: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../src/dev")
            .join(file)
    }

    fn made() -> String {
        let input: Input = serde_json::from_slice(
            &std::fs::read(dev("rules-input.json")).expect("rules-input.json"),
        )
        .expect("rules-input.json");
        let n = input.names;
        let names = GameNames {
            missions: n.missions,
            barter_shops: n.barter_shops,
            npcs: n.npcs,
            quest_categories: n.quest_categories,
            arbeits: n.arbeits,
            arbeit_renew_minutes: n.arbeit_renew_minutes,
            ..Default::default()
        };
        let made: BTreeMap<&str, ProgressNow> = input
            .progress
            .iter()
            .map(|(kind, p)| (kind.as_str(), progress_now(p, &names, input.at)))
            .collect();
        let mut s = serde_json::to_string_pretty(&made).expect("progress_now");
        s.push('\n');
        s
    }

    #[test]
    fn the_fake_backend_s_progress_now_is_what_the_rules_make_of_the_sample() {
        let kept = std::fs::read_to_string(dev("progress-now.json")).expect("progress-now.json");
        assert!(
            kept.replace("\r\n", "\n") == made(),
            "src/dev/progress-now.json is out of date: npm run fixture:rules"
        );
    }

    #[test]
    #[ignore = "writes src/dev/progress-now.json (npm run fixture:rules)"]
    fn write_progress_now() {
        std::fs::write(dev("progress-now.json"), made()).expect("progress-now.json");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{ArbeitInfo, MissionEntry};
    use crate::progress::{ArbeitBoardState, ArbeitJobState, QuestObjectiveState};

    fn names() -> GameNames {
        GameNames {
            npcs: [
                ("Duncan", "鄧肯"),
                ("Cat_Black", "黑貓"),
                ("Bird_A", "小鳥"),
                ("Bird_B", "小鳥"),
                ("Twin_A", "甲"),
                ("Twin_B", "乙"),
            ]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
            quest_words: [
                (QuestWordKind::World, "Tir", "堤爾"),
                (QuestWordKind::FakeItem, "Q_Gem", "小珠子"),
                (
                    QuestWordKind::Item,
                    "Rune_X",
                    "符文：%RUNETIER, Season01, 8% 碎片",
                ),
            ]
            .into_iter()
            .map(|(k, a, b)| ((k, a.to_string()), b.to_string()))
            .collect(),
            ..GameNames::default()
        }
    }

    fn t(s: &str) -> Piece {
        Piece::Text(s.into())
    }
    fn u(s: &str) -> Piece {
        Piece::Unknown(s.into())
    }

    #[test]
    fn game_texts_have_their_markers_filled_in_and_unknown_ones_kept_as_such() {
        let n = names();
        assert_eq!(game_text("向%npc,Duncan%說話", &n), [t("向鄧肯說話")]);
        assert_eq!(
            game_text("在$world,Tir$找<color=#fff>%item,X%</color>", &n),
            [t("在堤爾找"), u("item")]
        );
        assert_eq!(
            game_text(
                "在$world, Tir$找%fakeitem,Sub_X,Q_Gem%與%world,Nowhere%",
                &n
            ),
            [t("在堤爾找小珠子與"), u("world")]
        );
        assert_eq!(game_text("在%甲%與%乙%使用", &n), [t("在甲與乙使用")]);
        assert_eq!(game_text("收集%item,Rune_X%", &n), [t("收集符文：★8 碎片")]);
        assert_eq!(
            game_text("是%RUNETIER,Season01,8%符文", &n),
            [t("是★8符文")]
        );
        assert_eq!(game_text("<custom=a/>一\\n二", &n), [t("一\n二")]);
        assert_eq!(plain(&game_text("找%item,X%", &n), "…"), "找…");
        assert_eq!(whole(&game_text("找%item,X%", &n)), None);
    }

    #[test]
    fn an_npc_known_only_by_variants_is_named_only_when_they_all_show_alike() {
        let n = names();
        assert_eq!(npc_name(&n, "Duncan"), Some("鄧肯"));
        // One variant, or several shown alike: that name.
        assert_eq!(npc_name(&n, "Cat"), Some("黑貓"));
        assert_eq!(npc_name(&n, "Bird"), Some("小鳥"));
        // Variants shown differently: which the game means is not known.
        assert_eq!(npc_name(&n, "Twin"), None);
        assert_eq!(npc_name(&n, "Dog"), None);
        assert_eq!(game_text("$npc,Twin$的一餐", &n), [u("npc"), t("的一餐")]);
    }

    #[test]
    fn each_kind_of_quest_word_is_found_by_how_its_markers_are_written() {
        let kinds: Vec<_> = (1..)
            .map_while(|i| QuestWordKind::try_from(i).ok())
            .collect();
        assert_eq!(kinds.len(), 3, "a new kind needs a test case here");
        for k in kinds {
            let (marker, _) = quest_marker(k).expect("every kind is written somehow");
            assert_eq!(quest_word_kind(marker).map(|(found, _)| found), Some(k));
        }
        assert!(quest_word_kind("npc").is_none());
        let (_, arg) = quest_word_kind("fakeitem").unwrap();
        assert_eq!(
            arg(&["Sub_X", "Q_Gem"]),
            "Q_Gem",
            "a quest item: by its last argument"
        );
        let (_, arg) = quest_word_kind("world").unwrap();
        assert_eq!(arg(&["Tir"]), "Tir");
    }

    #[test]
    fn each_kind_of_unknown_marker_is_logged_once() {
        let mut d = Drift::default();
        let m = |v: &[(&str, u32)]| v.iter().map(|(k, n)| (k.to_string(), *n)).collect();
        assert_eq!(d.new_kinds(&m(&[("item", 2)])), [("item".to_string(), 2)]);
        assert_eq!(
            d.new_kinds(&m(&[("item", 3), ("world", 1)])),
            [("world".to_string(), 1)]
        );
        assert!(d.new_kinds(&m(&[("item", 1), ("world", 1)])).is_empty());
        assert_eq!(d.new_missions(&[3, 9].into()), [3, 9]);
        assert_eq!(d.new_missions(&[3, 4].into()), [4]);
    }

    #[test]
    fn the_next_reset_follows_the_one_told() {
        assert_eq!(next_reset(200.0, 100.0, 150.0), 200.0);
        assert_eq!(next_reset(100.0, 100.0, 250.0), 300.0);
        assert_eq!(next_reset(100.0, 100.0, 100.0), 200.0);
        assert_eq!(next_reset(0.0, 100.0, 250.0), 0.0);
    }

    fn mission_names() -> GameNames {
        let mut n = GameNames::default();
        let info = |goal, membership, start, end| MissionEntry {
            title: String::new(),
            description: String::new(),
            goal,
            membership,
            membership_name: String::new(),
            start,
            end,
        };
        n.missions = [
            (1, info(2, 0, 0.0, 0.0)),
            (2, info(1, 7, 0.0, 0.0)),
            (3, info(2, 0, 0.0, 400.0)),
            (4, info(1, 0, 400.0, 0.0)),
        ]
        .into_iter()
        .collect();
        n
    }

    fn char_with(daily: &[(u32, u32, bool)], reset: f64) -> CharacterProgress {
        CharacterProgress {
            id: "1".into(),
            daily: daily
                .iter()
                .map(|&(key, count, rewarded)| MissionProgress {
                    key,
                    count,
                    rewarded,
                })
                .collect(),
            daily_reset: reset,
            ..Default::default()
        }
    }

    #[test]
    fn missions_stand_as_open_then_with_counts_up_to_their_goal_and_none_past_a_reset() {
        let n = mission_names();
        let c = char_with(
            &[(1, 5, true), (2, 0, false), (3, 1, false), (4, 0, false)],
            1000.0,
        );
        let l = missions(&c, MissionKind::Daily, &n, None, 300.0);
        assert_eq!(
            l.rows
                .iter()
                .map(|r| (r.key, r.count, r.goal, r.done))
                .collect::<Vec<_>>(),
            [
                (1, 2, Some(2), true),
                (2, 0, Some(1), false),
                (3, 1, Some(2), false)
            ],
            "mission 4 not open yet; counts up to the goal"
        );
        assert_eq!((l.reset, l.stale), (1000.0, false));
        // Swapped in later: 4 open, 3 gone.
        let later = missions(&c, MissionKind::Daily, &n, None, 500.0);
        assert_eq!(
            later.rows.iter().map(|r| r.key).collect::<Vec<_>>(),
            [1, 2, 4]
        );
        // Past the reset: started over, nothing counted or taken till told again.
        let past = missions(&c, MissionKind::Daily, &n, None, 1000.0 + DAY + 5.0);
        assert!(past.stale);
        assert_eq!(past.reset, 1000.0 + 2.0 * DAY);
        assert!(past.rows.iter().all(|r| r.count == 0 && !r.rewarded));
    }

    #[test]
    fn a_mission_whose_goal_the_game_data_does_not_give_has_none_and_is_not_done() {
        let mut n = mission_names();
        n.missions.get_mut(&1).unwrap().goal = 0;
        let c = char_with(&[(1, 5, false), (9, 3, false)], 1000.0);
        let l = missions(&c, MissionKind::Daily, &n, None, 300.0);
        assert_eq!(
            l.rows
                .iter()
                .map(|r| (r.key, r.count, r.goal, r.done))
                .collect::<Vec<_>>(),
            [(1, 5, None, false), (9, 3, None, false)],
            "a goal of 0, and a mission not in the data: not known, the count as told"
        );
        let p = Progress {
            characters: vec![c],
        };
        assert_eq!(progress_now(&p, &n, 300.0).unknown_missions, [1, 9].into());
    }

    #[test]
    fn a_mission_needing_a_membership_is_locked_only_when_the_account_is_known_not_to_hold_it() {
        let n = mission_names();
        let c = char_with(&[(2, 0, false)], 1000.0);
        let locked = |held: Option<&[MembershipState]>| {
            missions(&c, MissionKind::Daily, &n, held, 300.0).rows[0].locked
        };
        assert!(!locked(None), "not known");
        assert!(locked(Some(&[])));
        let m = |expire| MembershipState {
            key: 7,
            start: 0.0,
            expire,
        };
        assert!(!locked(Some(&[m(500.0)])));
        assert!(locked(Some(&[m(200.0)])), "expired then");
        assert_eq!(
            missions(&c, MissionKind::Daily, &n, None, 300.0).rows[0].membership,
            7
        );
    }

    fn shop_names() -> GameNames {
        let mut n = GameNames::default();
        let product = |key, limit, scope| BarterProduct {
            key,
            limit,
            scope,
            item: format!("物{key}"),
            amount: 1,
            ..Default::default()
        };
        n.barter_shops = vec![BarterShop {
            key: 9,
            cycle: BarterCycle::Daily,
            products: vec![
                product(1, 3, BarterScope::Account),
                product(2, 3, BarterScope::Character),
                product(3, 0, BarterScope::Character),
            ],
            ..Default::default()
        }];
        n
    }

    fn bought(id: &str, reset: f64, b: &[(u32, f64, u32)]) -> CharacterProgress {
        CharacterProgress {
            id: id.into(),
            daily_reset: reset,
            records: Some(Records {
                barter: Some(
                    b.iter()
                        .map(|&(product, last_buy, count)| BarterPurchaseState {
                            product,
                            last_buy,
                            count,
                        })
                        .collect(),
                ),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn what_is_left_counts_this_cycle_only_and_the_account_s_latest_for_one_per_account() {
        let n = shop_names();
        let now = 100.0 * DAY + 10.0;
        let reset = 101.0 * DAY;
        let a = bought("a", reset, &[(1, now - 5.0, 1), (2, now - 5.0, 3)]);
        // The other character bought the account's product later, twice; and its own long ago.
        let b = bought("b", reset, &[(1, now - 1.0, 2), (2, 50.0 * DAY, 3)]);
        let all = vec![a.clone(), b.clone()];
        let account = latest_purchases(&all);
        let lefts = |s: &[ShopStock]| {
            s[0].rows
                .iter()
                .map(|r| (r.key, r.left))
                .collect::<Vec<_>>()
        };
        let s = shop_stocks(&a, &account, &n, now);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].reset, reset);
        assert_eq!(lefts(&s), [(1, Some(1)), (2, Some(0)), (3, Some(1))]);
        assert_eq!(
            lefts(&shop_stocks(&b, &account, &n, now)),
            [(1, Some(1)), (2, Some(3)), (3, Some(1))],
            "b's own purchase is of an earlier cycle"
        );
        // Sold out: back at the reset; only those followed, of the scope asked.
        let tracked: HashSet<u32> = [1, 2, 3].into();
        let keys = |m: HashMap<i64, Vec<&BarterProduct>>| {
            m.into_iter()
                .map(|(r, v)| (r, v.iter().map(|p| p.key).collect::<Vec<_>>()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(sold_out(&n, &tracked, &a, &account, false, now)),
            [(reset as i64, vec![2])]
        );
        assert!(sold_out(&n, &[1].into(), &a, &account, false, now).is_empty());
        assert!(sold_out(&n, &tracked, &a, &account, true, now).is_empty());
    }

    #[test]
    fn what_is_left_is_not_known_in_a_shop_whose_cycle_is_not_known() {
        let mut n = shop_names();
        n.barter_shops[0].cycle = BarterCycle::Unknown;
        let now = 100.0 * DAY;
        let a = bought("a", 101.0 * DAY, &[(2, now - 5.0, 3)]);
        let s = shop_stocks(&a, &latest_purchases([&a]), &n, now);
        assert_eq!(s[0].reset, 0.0);
        assert_eq!(
            s[0].rows
                .iter()
                .map(|r| (r.key, r.left))
                .collect::<Vec<_>>(),
            [(1, None), (2, None), (3, Some(1))]
        );
        assert!(
            sold_out(
                &n,
                &[1, 2, 3].into(),
                &a,
                &latest_purchases([&a]),
                false,
                now
            )
            .is_empty()
        );
    }

    #[test]
    fn a_weekly_shop_follows_the_weekly_reset() {
        let mut n = shop_names();
        n.barter_shops[0].cycle = BarterCycle::Weekly;
        let now = 100.0 * DAY;
        let mut a = bought("a", 101.0 * DAY, &[(2, now - 3.0 * DAY, 1)]);
        a.weekly_reset = 102.0 * DAY;
        let s = shop_stocks(&a, &HashMap::new(), &n, now);
        assert_eq!(s[0].reset, 102.0 * DAY);
        // Bought five days before the reset: in this week's cycle, though before the day's.
        assert_eq!(s[0].rows[1].left, Some(2));
    }

    #[test]
    fn a_product_not_on_sale_is_left_out() {
        let mut n = shop_names();
        n.barter_shops[0].products[0].start = 200.0;
        n.barter_shops[0].products[1].end = 50.0;
        let a = bought("a", 101.0 * DAY, &[]);
        let s = shop_stocks(&a, &HashMap::new(), &n, 100.0);
        assert_eq!(s[0].rows.iter().map(|r| r.key).collect::<Vec<_>>(), [3]);
        n.barter_shops[0].products[2].end = 50.0;
        assert!(shop_stocks(&a, &HashMap::new(), &n, 100.0).is_empty());
    }

    #[test]
    fn quests_stand_with_their_texts_filled_in_and_whether_they_are_ready() {
        let mut n = names();
        n.quest_categories = [
            ("Side_A".to_string(), "Guide".to_string()),
            ("Side_B".to_string(), "Other".to_string()),
        ]
        .into_iter()
        .collect();
        let q = |name: &str, status, objectives: Vec<(i64, i64)>, deadline| QuestState {
            name: name.into(),
            title: "找%npc,Duncan%".into(),
            npc: "Cat".into(),
            status,
            deadline,
            objectives: objectives
                .into_iter()
                .map(|(count, goal)| QuestObjectiveState {
                    text: "收集%item,X%".into(),
                    count,
                    goal,
                })
                .collect(),
            ..Default::default()
        };
        let r = Records {
            quests: Some(vec![
                q("Side_A", QuestStatus::Accepted, vec![(3, 3), (1, 1)], 100.0),
                q("Side_B", QuestStatus::Accepted, vec![(3, 3), (0, 0)], 0.0),
                q("Main", QuestStatus::Open, vec![], 0.0),
            ]),
            ..Default::default()
        };
        let rows = quests(&r, &n, 200.0).unwrap();
        assert_eq!(rows[0].title, [t("找鄧肯")]);
        assert_eq!(rows[0].npc, "黑貓");
        assert_eq!(rows[0].objectives[0].text, [t("收集"), u("item")]);
        assert_eq!(
            rows.iter()
                .map(|x| (x.phase, x.filter, x.expired))
                .collect::<Vec<_>>(),
            [
                (QuestPhase::Ready, Some(QuestFilter::Guide), true),
                (QuestPhase::Accepted, Some(QuestFilter::Etc), false),
                (QuestPhase::Open, None, false),
            ],
            "a goal not known is not met"
        );
        assert_eq!(quests(&Records::default(), &n, 0.0), None);
    }

    #[test]
    fn the_job_board_stands_taken_first_with_where_each_is_and_when_it_is_renewed() {
        let mut n = names();
        n.arbeit_renew_minutes = 720;
        n.arbeits = [
            (
                2,
                ArbeitInfo {
                    title: "偵察$moongate, Gate_A$".into(),
                    npc: "表上的人".into(),
                    place: "村莊".into(),
                    ..Default::default()
                },
            ),
            (
                4,
                ArbeitInfo {
                    title: "週幾".into(),
                    kind: crate::game::ArbeitKind::DayOfWeek,
                    ..Default::default()
                },
            ),
        ]
        .into_iter()
        .collect();
        let job = |quest, status, npc: &str| ArbeitJobState {
            quest,
            title: format!("$npc,{npc}$的一餐"),
            status,
            npc: npc.into(),
            ..Default::default()
        };
        let r = Records {
            arbeit: Some(ArbeitBoardState {
                jobs: vec![
                    job(1, ArbeitStatus::Done, "Duncan"),
                    job(2, ArbeitStatus::Open, "Nobody"),
                    job(3, ArbeitStatus::Accepted, "Bird"),
                    job(4, ArbeitStatus::Open, "Lassar"),
                ],
                renewed: 1000.0,
            }),
            ..Default::default()
        };
        let b = arbeit(&r, &n, 2000.0).unwrap();
        assert_eq!(
            b.rows.iter().map(|x| x.quest).collect::<Vec<_>>(),
            [3, 2, 4, 1]
        );
        assert_eq!(b.rows[0].title, [t("小鳥的一餐")]);
        // Counted to its giver, a scouting job too (not the moon gate its title names).
        assert_eq!(b.rows[1].spot, "Nobody");
        assert_eq!(b.rows[0].spot, "Bird");
        // One of given weekdays is counted to where it is done, which no table gives: none.
        assert_eq!(b.rows[2].spot, "");
        // Its giver as the game names it, else as the job table does.
        assert_eq!(b.rows[1].npc, "表上的人");
        assert_eq!(b.rows[1].place, "村莊");
        assert_eq!((b.done, b.next, b.stale), (1, 1000.0 + 720.0 * 60.0, false));
        assert!(arbeit(&r, &n, 1000.0 + 720.0 * 60.0).unwrap().stale);
    }

    #[test]
    fn progress_now_counts_the_markers_left_unknown() {
        let n = names();
        let p = Progress {
            characters: vec![CharacterProgress {
                id: "1".into(),
                records: Some(Records {
                    quests: Some(vec![QuestState {
                        title: "找%item,X%與%world,Nowhere%".into(),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }),
                ..Default::default()
            }],
        };
        let s = progress_now(&p, &n, 0.0);
        assert_eq!(
            s.unknown_markers,
            [("item".to_string(), 1), ("world".to_string(), 1)]
                .into_iter()
                .collect()
        );
        assert_eq!(s.characters[0].id, "1");
    }

    #[test]
    fn item_names_are_shown_with_their_markers_filled_in_or_left_empty() {
        let mut n = names();
        n.items.insert(
            1,
            crate::game::ItemLabel {
                name: "%RUNETIER,S,3%符文".into(),
                ..Default::default()
            },
        );
        n.items.insert(
            2,
            crate::game::ItemLabel {
                name: "%item,Nope%".into(),
                ..Default::default()
            },
        );
        let (s, unknown) = shown_names(n);
        assert_eq!(s.items[&1].name, "★3符文");
        assert_eq!(s.items[&2].name, "");
        assert_eq!(unknown, [("item".to_string(), 1)].into_iter().collect());
    }
}
