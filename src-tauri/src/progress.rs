//! Daily and weekly missions of each of our characters, and their abyss, raid and dimension hole records,
//! as last told, kept between runs.
//!
//! The core tells each whole when a connection opens, before our character is known on it, and whole
//! again after each change. Those told on opening are held until our character is named on that
//! connection; changes after it are our character's of the moment.

use crate::game::GearEffect;
use mmk_proto::v1::{self, ActorKind, event::Kind};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One mission: its mission key (names and goals are in `GameNames::missions`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MissionState {
    pub key: u32,
    pub count: u32,
    /// Its reward was taken.
    pub rewarded: bool,
}

/// A character's missions as last told.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CharacterProgress {
    pub name: String,
    /// When they were last told (Unix seconds).
    pub updated: f64,
    pub daily: Vec<MissionState>,
    pub weekly: Vec<MissionState>,
    /// Milestone rewards taken (milestone numbers).
    pub daily_milestones: Vec<u32>,
    pub weekly_milestones: Vec<u32>,
    /// When daily and weekly missions start over (Unix seconds; 0: not known). Past it, what is here is
    /// of the time before.
    pub daily_reset: f64,
    pub weekly_reset: f64,
    /// Abyss, raid and dimension hole records, once told.
    #[serde(default)]
    pub records: Option<Records>,
}

/// A character's abyss, raid and dimension hole records as last told (names in `GameNames`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Records {
    /// When they were last told (Unix seconds).
    pub updated: f64,
    pub abyss_seasons: Vec<AbyssSeasonState>,
    pub abyss_dungeons: Vec<AbyssStageState>,
    pub raid_groups: Vec<RaidGroupState>,
    pub raids: Vec<RaidState>,
    pub dimension: Option<DimensionState>,
    /// The account's memberships (one that includes others is listed with them).
    pub memberships: Vec<MembershipState>,
    /// Summoning barrier rewards the character can still take.
    pub summon_circle_rewards: Option<u32>,
    /// The part-time job board, once told.
    pub arbeit: Option<ArbeitBoardState>,
    /// What was bought in the barter shops, once told.
    pub barter: Option<Vec<BarterPurchaseState>>,
    /// What the character holds, once told.
    pub inventory: Option<InventoryState>,
    /// What the altering (processing) facilities are making, once told.
    pub altering: Option<AlteringState>,
    /// The quests the game's quest log lists (not the part-time jobs), once told.
    pub quests: Option<Vec<QuestState>>,
}

/// A quest of the character's, as the game told it (text may hold the game's own markers).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct QuestState {
    /// Its active quest.
    pub instance: u64,
    /// Its quest (the client's id).
    pub quest: u64,
    pub kind: QuestKind,
    /// The client's own name for it.
    pub name: String,
    pub title: String,
    pub description: String,
    /// Who gives it (internal name; shown as `GameNames::npcs` names it).
    pub npc: String,
    pub status: QuestStatus,
    /// When it was accepted (Unix seconds; 0: not yet).
    pub accepted: f64,
    /// When it must be done by (Unix seconds; 0: no limit or not accepted).
    pub deadline: f64,
    /// Its reward was taken.
    pub rewarded: bool,
    /// The step it is at (0-based; -1: not accepted) and its title.
    pub step: i32,
    pub step_title: String,
    /// What the step asks, with the progress.
    pub objectives: Vec<QuestObjectiveState>,
    /// It can be done again.
    pub repeatable: bool,
    /// Its giver's portrait (`IconKind::Npc`; empty: none).
    pub npc_icon: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct QuestObjectiveState {
    pub text: String,
    pub count: i64,
    /// What it takes (0: not known).
    pub goal: i64,
}

/// The client's quest types (`main`, `side`, `lowMain`, `event`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum QuestKind {
    #[default]
    Unknown,
    Main,
    Side,
    LowMain,
    Event,
}

/// Where a quest is (`open`: not accepted).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum QuestStatus {
    #[default]
    Open,
    Accepted,
    Done,
}

/// What the character holds: items by kind, and money.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InventoryState {
    pub items: Vec<ItemStockState>,
    pub wallet: Vec<MoneyStockState>,
    /// Gems and runes held.
    pub socketables: Vec<SocketableStockState>,
    /// Every piece of equipment held, worn or not.
    pub equipment: Vec<HeldEquipmentState>,
}

/// One piece of equipment held (`GameNames.equipment` key).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HeldEquipmentState {
    /// Its instance, as a decimal string (it does not fit a JS number).
    pub id: String,
    pub key: u32,
    pub enhance: u32,
    pub place: ItemPlace,
    /// Worn now.
    pub equipped: bool,
}

/// Where an item is held (`unknown`: not told).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ItemPlace {
    #[default]
    Unknown,
    Bag,
    AccountStorage,
    CharacterStorage,
}

/// How many of a gem or a rune (`GameNames.socketables` key) are held.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SocketableStockState {
    pub key: u32,
    pub count: u32,
    /// What this one gives, its own rolls counted (gems of one key with other rolls are other stocks).
    pub effects: Vec<GearEffect>,
}

/// How many of an item (`BarterProduct.price_key`) are in the bag and in the storages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ItemStockState {
    pub key: u32,
    pub bag: u32,
    /// The account's storage (the same for every character), and the character's own.
    pub account_storage: u32,
    pub character_storage: u32,
}

/// How much of a money (`BarterProduct.price_money`) is held.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MoneyStockState {
    pub money: u32,
    pub amount: i64,
}

/// The altering facilities, each with its queue (names in `GameNames::altering_items`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AlteringState {
    pub queues: Vec<AlteringQueueState>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AlteringQueueState {
    pub facility: AlteringFacility,
    /// In the order they are made: each starts when the one before it ends. One done stays until its result is taken.
    pub works: Vec<AlteringWorkState>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AlteringWorkState {
    /// What it makes (`GameNames::altering_items`).
    pub item: u32,
    /// When it starts and ends (Unix seconds).
    pub start: f64,
    pub end: f64,
}

/// An altering facility, by what it works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum AlteringFacility {
    #[default]
    Unknown,
    Metal,
    Wood,
    Cloth,
    Leather,
    Medicine,
    Food,
}

impl AlteringFacility {
    pub fn from_proto(f: v1::AlteringFacility) -> Self {
        match f {
            v1::AlteringFacility::Metal => Self::Metal,
            v1::AlteringFacility::Wood => Self::Wood,
            v1::AlteringFacility::Cloth => Self::Cloth,
            v1::AlteringFacility::Leather => Self::Leather,
            v1::AlteringFacility::Medicine => Self::Medicine,
            v1::AlteringFacility::Food => Self::Food,
            v1::AlteringFacility::Unspecified => Self::Unknown,
        }
    }
}

/// The last purchase of a barter shop product (names in `GameNames::barter_shops`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BarterPurchaseState {
    /// `BarterProduct.key`.
    pub product: u32,
    /// When it was last bought (Unix seconds), and how many times in the cycle that was in.
    pub last_buy: f64,
    pub count: u32,
}

/// The part-time job board (names in `GameNames::arbeits`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ArbeitBoardState {
    pub jobs: Vec<ArbeitJobState>,
    /// When it was last renewed (Unix seconds; 0: not known).
    pub renewed: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ArbeitJobState {
    /// Its quest, as in `GameNames::arbeits`.
    pub quest: u64,
    /// Its title as the game told it (for a job the names lack).
    pub title: String,
    pub status: ArbeitStatus,
    /// When it was accepted (Unix seconds; 0: not yet).
    pub accepted: f64,
    /// When it must be done by (Unix seconds; 0: no limit or not accepted).
    pub deadline: f64,
    /// Its reward was taken.
    pub rewarded: bool,
    /// Who gives it (internal name; shown as `GameNames::npcs` names it).
    #[serde(default)]
    pub npc: String,
    /// Its giver's portrait (`IconKind::Npc`; empty: none).
    pub npc_icon: String,
}

/// Where a part-time job is (`open`: on the board, not taken).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ArbeitStatus {
    #[default]
    Open,
    Accepted,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MembershipState {
    pub key: u32,
    /// When it began and ends (Unix seconds).
    pub start: f64,
    pub expire: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssSeasonState {
    pub key: u32,
    /// When its reward cycle began (Unix seconds; 0: not known).
    pub cycle_start: f64,
    /// Cycle rewards taken in it.
    pub rewards_taken: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssStageState {
    pub key: u32,
    pub clears: u32,
    pub cycle_clears: u32,
    /// Last entered in the current cycle (Unix seconds; 0: not in it).
    pub cycle_entered: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RaidGroupState {
    pub key: u32,
    /// Extra rewards on top of the group's own.
    pub extra_rewards: u32,
    pub extra_reward_increments: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RaidState {
    pub key: u32,
    pub clears: u32,
    /// Rewards taken from it in the current schedule.
    pub rewards_taken: u32,
}

/// Dimension hole entries, as the game counts them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DimensionState {
    pub available_today: u32,
    pub available_total: u32,
    pub daily: u32,
    pub weekly: u32,
}

impl From<&v1::Records> for Records {
    fn from(r: &v1::Records) -> Self {
        Records {
            updated: r.t,
            abyss_seasons: r
                .abyss_seasons
                .iter()
                .map(|x| AbyssSeasonState {
                    key: x.key,
                    cycle_start: x.cycle_start,
                    rewards_taken: x.rewards_taken,
                })
                .collect(),
            abyss_dungeons: r
                .abyss_dungeons
                .iter()
                .map(|x| AbyssStageState {
                    key: x.key,
                    clears: x.clears,
                    cycle_clears: x.cycle_clears,
                    cycle_entered: x.cycle_entered,
                })
                .collect(),
            raid_groups: r
                .raid_groups
                .iter()
                .map(|x| RaidGroupState {
                    key: x.key,
                    extra_rewards: x.extra_rewards,
                    extra_reward_increments: x.extra_reward_increments,
                })
                .collect(),
            raids: r
                .raids
                .iter()
                .map(|x| RaidState {
                    key: x.key,
                    clears: x.clears,
                    rewards_taken: x.rewards_taken,
                })
                .collect(),
            memberships: r
                .memberships
                .iter()
                .map(|m| MembershipState {
                    key: m.key,
                    start: m.start,
                    expire: m.expire,
                })
                .collect(),
            dimension: r.dimension.map(|d| DimensionState {
                available_today: d.available_today,
                available_total: d.available_total,
                daily: d.daily,
                weekly: d.weekly,
            }),
            summon_circle_rewards: r.summon_circle_rewards,
            arbeit: r.arbeit.as_ref().map(|b| ArbeitBoardState {
                jobs: b
                    .jobs
                    .iter()
                    .map(|j| ArbeitJobState {
                        quest: j.quest,
                        title: j.title.clone(),
                        status: match j.status() {
                            v1::ArbeitStatus::Accepted => ArbeitStatus::Accepted,
                            v1::ArbeitStatus::Done => ArbeitStatus::Done,
                            v1::ArbeitStatus::Open | v1::ArbeitStatus::Unspecified => {
                                ArbeitStatus::Open
                            }
                        },
                        accepted: j.accepted,
                        deadline: j.deadline,
                        rewarded: j.rewarded,
                        npc: j.npc.clone(),
                        npc_icon: j.npc_icon.clone(),
                    })
                    .collect(),
                renewed: b.renewed,
            }),
            quests: r.quests.as_ref().map(|b| {
                b.quests
                    .iter()
                    .map(|q| QuestState {
                        instance: q.instance,
                        quest: q.quest,
                        kind: match q.kind() {
                            v1::QuestKind::Main => QuestKind::Main,
                            v1::QuestKind::Side => QuestKind::Side,
                            v1::QuestKind::LowMain => QuestKind::LowMain,
                            v1::QuestKind::Event => QuestKind::Event,
                            v1::QuestKind::Unspecified => QuestKind::Unknown,
                        },
                        name: q.name.clone(),
                        title: q.title.clone(),
                        description: q.description.clone(),
                        npc: q.npc.clone(),
                        npc_icon: q.npc_icon.clone(),
                        status: match q.status() {
                            v1::QuestStatus::Accepted => QuestStatus::Accepted,
                            v1::QuestStatus::Done => QuestStatus::Done,
                            v1::QuestStatus::Open | v1::QuestStatus::Unspecified => {
                                QuestStatus::Open
                            }
                        },
                        accepted: q.accepted,
                        deadline: q.deadline,
                        rewarded: q.rewarded,
                        step: q.step,
                        step_title: q.step_title.clone(),
                        objectives: q
                            .objectives
                            .iter()
                            .map(|o| QuestObjectiveState {
                                text: o.text.clone(),
                                count: o.count,
                                goal: o.goal,
                            })
                            .collect(),
                        repeatable: q.repeatable,
                    })
                    .collect()
            }),
            barter: r.barter.as_ref().map(|b| {
                b.purchases
                    .iter()
                    .map(|p| BarterPurchaseState {
                        product: p.product,
                        last_buy: p.last_buy,
                        count: p.count,
                    })
                    .collect()
            }),
            inventory: r.inventory.as_ref().map(|i| InventoryState {
                items: i
                    .items
                    .iter()
                    .map(|x| ItemStockState {
                        key: x.key,
                        bag: x.bag,
                        account_storage: x.account_storage,
                        character_storage: x.character_storage,
                    })
                    .collect(),
                wallet: i
                    .wallet
                    .iter()
                    .map(|m| MoneyStockState {
                        money: m.money,
                        amount: m.amount,
                    })
                    .collect(),
                socketables: i
                    .socketables
                    .iter()
                    .map(|s| SocketableStockState {
                        key: s.key,
                        count: s.count,
                        effects: s.effects.iter().map(GearEffect::from).collect(),
                    })
                    .collect(),
                equipment: i
                    .equipment
                    .iter()
                    .map(|e| HeldEquipmentState {
                        id: e.id.to_string(),
                        key: e.key,
                        enhance: e.enhance,
                        place: match e.place() {
                            v1::ItemPlace::Bag => ItemPlace::Bag,
                            v1::ItemPlace::AccountStorage => ItemPlace::AccountStorage,
                            v1::ItemPlace::CharacterStorage => ItemPlace::CharacterStorage,
                            v1::ItemPlace::Unspecified => ItemPlace::Unknown,
                        },
                        equipped: e.equipped,
                    })
                    .collect(),
            }),
            altering: r.altering.as_ref().map(|a| AlteringState {
                queues: a
                    .queues
                    .iter()
                    .map(|q| AlteringQueueState {
                        facility: AlteringFacility::from_proto(q.facility()),
                        works: q
                            .works
                            .iter()
                            .map(|w| AlteringWorkState {
                                item: w.item,
                                start: w.start,
                                end: w.end,
                            })
                            .collect(),
                    })
                    .collect(),
            }),
        }
    }
}

/// Every character's, the one told of last first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub characters: Vec<CharacterProgress>,
}

#[derive(Debug, Default)]
pub struct Book {
    pub progress: Progress,
    /// Missions and records told on a connection whose character is not named yet.
    pending: Option<v1::Missions>,
    pending_records: Option<v1::Records>,
    /// Our character on the connection in use, once named.
    me: Option<String>,
}

impl Book {
    pub fn new(progress: Progress) -> Self {
        Self {
            progress,
            ..Default::default()
        }
    }

    /// What another profile keeps, in place of what is kept (what is waiting for our character's name stays).
    pub fn replace(&mut self, progress: Progress) {
        self.progress = progress;
    }

    /// Our character on the connection in use, once named.
    pub fn me(&self) -> Option<&str> {
        self.me.as_deref()
    }
    /// Take in an event; true if what is kept changed.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        match e.kind.as_ref() {
            Some(Kind::Missions(m)) => {
                // Told on opening a connection: perhaps of another character.
                if m.snapshot {
                    self.me = None;
                }
                match self.me.clone() {
                    Some(name) => self.put(&name, m),
                    None => {
                        self.pending = Some(m.clone());
                        false
                    }
                }
            }
            Some(Kind::Records(r)) => {
                if r.snapshot {
                    self.me = None;
                }
                match self.me.clone() {
                    Some(name) => self.put_records(&name, r),
                    None => {
                        self.pending_records = Some(r.clone());
                        false
                    }
                }
            }
            Some(Kind::Actor(a)) if a.kind == ActorKind::Self_ as i32 => {
                a.name.as_deref().is_some_and(|n| self.named(n))
            }
            Some(Kind::SelfNamed(n)) => self.named(&n.name),
            _ => false,
        }
    }

    fn named(&mut self, name: &str) -> bool {
        self.me = Some(name.to_string());
        let missions = self.pending.take().is_some_and(|m| self.put(name, &m));
        let records = self
            .pending_records
            .take()
            .is_some_and(|r| self.put_records(name, &r));
        missions || records
    }

    /// `name`'s entry, moved first (made if new).
    fn character(&mut self, name: &str) -> &mut CharacterProgress {
        let v = &mut self.progress.characters;
        let c = v
            .iter()
            .position(|x| x.name == name)
            .map(|i| v.remove(i))
            .unwrap_or_else(|| CharacterProgress {
                name: name.to_string(),
                ..Default::default()
            });
        v.insert(0, c);
        &mut v[0]
    }

    fn put_records(&mut self, name: &str, r: &v1::Records) -> bool {
        let new = Records::from(r);
        let c = self.character(name);
        let old = c.records.replace(new.clone());
        // Told again unchanged on each new connection: not worth saving again.
        old.is_none_or(|o| {
            Records {
                updated: new.updated,
                ..o.clone()
            } != new
                || o.updated + 3600.0 < new.updated
        })
    }

    fn put(&mut self, name: &str, m: &v1::Missions) -> bool {
        let list = |v: &[v1::Mission]| {
            v.iter()
                .map(|x| MissionState {
                    key: x.key,
                    count: x.count,
                    rewarded: x.rewarded,
                })
                .collect()
        };
        let records = self
            .progress
            .characters
            .iter()
            .find(|x| x.name == name)
            .and_then(|x| x.records.clone());
        let c = CharacterProgress {
            records,
            name: name.to_string(),
            updated: m.t,
            daily: list(&m.daily),
            weekly: list(&m.weekly),
            daily_milestones: m.daily_milestones.clone(),
            weekly_milestones: m.weekly_milestones.clone(),
            daily_reset: m.daily_reset,
            weekly_reset: m.weekly_reset,
        };
        let v = &mut self.progress.characters;
        let old = v.iter().position(|x| x.name == name).map(|i| v.remove(i));
        // Told again unchanged on each new connection: not worth saving again.
        let changed = old.as_ref().is_none_or(|o| {
            CharacterProgress {
                updated: c.updated,
                ..o.clone()
            } != c
        });
        v.insert(0, c);
        changed || old.is_some_and(|o| o.updated + 3600.0 < m.t)
    }
}

/// Read what an earlier run kept (nothing if there is none or it does not read).
pub fn load(path: &Path) -> Progress {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Write `p` whole or not at all.
pub fn save(path: &Path, p: &Progress) {
    let Ok(b) = serde_json::to_vec(p) else { return };
    if let Err(e) = crate::fs::write_atomic(path, &b) {
        crate::log::warn(format_args!("progress: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(k: Kind) -> v1::Event {
        v1::Event { kind: Some(k) }
    }

    fn missions(t: f64, snapshot: bool, count: u32) -> v1::Event {
        ev(Kind::Missions(v1::Missions {
            t,
            snapshot,
            daily: vec![v1::Mission {
                key: 7,
                count,
                rewarded: false,
            }],
            daily_reset: 100.0,
            ..Default::default()
        }))
    }

    fn me(name: &str) -> v1::Event {
        ev(Kind::Actor(v1::Actor {
            id: 1,
            kind: ActorKind::Self_ as i32,
            name: Some(name.into()),
            ..Default::default()
        }))
    }

    fn counts(b: &Book) -> Vec<(String, u32)> {
        b.progress
            .characters
            .iter()
            .map(|c| (c.name.clone(), c.daily[0].count))
            .collect()
    }

    #[test]
    fn told_on_opening_waits_for_the_character() {
        let mut b = Book::default();
        assert!(!b.event(&missions(1.0, true, 0)));
        assert!(b.event(&me("甲")));
        assert!(b.event(&missions(2.0, false, 1)));
        // Another character: told again on its connection, before it is named.
        assert!(!b.event(&missions(3.0, true, 5)));
        assert!(b.event(&me("乙")));
        assert_eq!(counts(&b), [("乙".into(), 5), ("甲".into(), 1)]);
        // Back to the first, told unchanged: kept, not worth saving.
        b.event(&missions(4.0, true, 1));
        assert!(!b.event(&me("甲")));
        assert_eq!(counts(&b), [("甲".into(), 1), ("乙".into(), 5)]);
        assert_eq!(b.progress.characters[0].updated, 4.0);
    }

    #[test]
    fn a_change_before_the_character_is_named_waits_too() {
        let mut b = Book::default();
        assert!(!b.event(&missions(1.0, false, 2)));
        assert!(b.event(&ev(Kind::SelfNamed(v1::SelfNamed {
            t: 1.5,
            name: "甲".into(),
            job: None
        }))));
        assert_eq!(counts(&b), [("甲".into(), 2)]);
    }

    fn records(t: f64, snapshot: bool, today: u32) -> v1::Event {
        let dimension = Some(v1::DimensionCounts {
            available_today: today,
            ..Default::default()
        });
        ev(Kind::Records(v1::Records {
            t,
            snapshot,
            raids: vec![v1::RaidRecord {
                key: 3,
                clears: 1,
                rewards_taken: 1,
            }],
            dimension,
            ..Default::default()
        }))
    }

    #[test]
    fn records_are_kept_with_the_missions() {
        let mut b = Book::default();
        b.event(&missions(1.0, true, 0));
        assert!(!b.event(&records(1.0, true, 3)));
        assert!(b.event(&me("甲")));
        assert!(b.event(&records(2.0, false, 2)));
        assert!(!b.event(&records(2.5, false, 2)));
        // The missions told again keep the records.
        b.event(&missions(3.0, false, 1));
        let c = &b.progress.characters[0];
        assert_eq!((c.name.as_str(), c.daily[0].count), ("甲", 1));
        let r = c.records.as_ref().unwrap();
        assert_eq!(
            (
                r.dimension.as_ref().unwrap().available_today,
                r.raids[0].rewards_taken
            ),
            (2, 1)
        );
    }

    #[test]
    fn kept_between_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("progress.json");
        let mut b = Book::default();
        b.event(&missions(1.0, true, 3));
        b.event(&me("甲"));
        save(&p, &b.progress);
        assert_eq!(load(&p), b.progress);
        assert_eq!(load(&dir.join("none.json")), Progress::default());
    }

    #[test]
    fn equipment_held_is_kept_with_its_place() {
        let held = |id, place: v1::ItemPlace, equipped| v1::HeldEquipment {
            id,
            key: 7,
            enhance: 3,
            place: place as i32,
            equipped,
        };
        let r = v1::Records {
            inventory: Some(v1::InventoryRecords {
                equipment: vec![
                    held(u64::MAX, v1::ItemPlace::Bag, true),
                    held(2, v1::ItemPlace::AccountStorage, false),
                    held(3, v1::ItemPlace::CharacterStorage, false),
                    held(4, v1::ItemPlace::Unspecified, false),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        let got: Vec<(String, ItemPlace, bool)> = Records::from(&r)
            .inventory
            .unwrap()
            .equipment
            .into_iter()
            .map(|e| (e.id, e.place, e.equipped))
            .collect();
        assert_eq!(
            got,
            [
                // The whole instance, as a string: it does not fit a JS number.
                (u64::MAX.to_string(), ItemPlace::Bag, true),
                ("2".into(), ItemPlace::AccountStorage, false),
                ("3".into(), ItemPlace::CharacterStorage, false),
                ("4".into(), ItemPlace::Unknown, false),
            ]
        );
    }
}
