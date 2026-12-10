//! Daily and weekly missions of each of our characters, and their abyss, raid and dimension hole records,
//! as last told, kept between runs.
//!
//! Each is kept by the character's key (`SelfIdentity`), not its name. The core tells whose game it is
//! (`SelfIdentity`) before the missions and records of the personal state that says so, and tells each whole
//! again after each change; those told before any `SelfIdentity` (a capture begun on a connection already open)
//! are held until it comes.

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
    /// The character's key (`SelfIdentity.character_id`, in decimal): what the entry is found by.
    pub id: String,
    /// Its name as last told (empty until told).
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
    /// Missions and records told before whose game it is was told.
    pending: Option<v1::Missions>,
    pending_records: Option<v1::Records>,
    /// Our character's key on the connection in use, once told (`SelfIdentity`).
    me: Option<u64>,
    /// Its name, once told.
    name: Option<String>,
    /// The file it was read from could not be opened: it is not written over.
    unreadable: bool,
}

impl Book {
    pub fn new(kept: Kept) -> Self {
        let mut b = Self::default();
        b.replace(kept);
        b
    }

    /// What another profile keeps, in place of what is kept (what is waiting for our character's key stays).
    pub fn replace(&mut self, kept: Kept) {
        self.unreadable = !kept.writable();
        self.progress = kept.progress();
    }

    /// Whether what is kept may be written to the file it was read from.
    pub fn writable(&self) -> bool {
        !self.unreadable
    }

    /// The file that could not be opened, read again: once it opens, what it holds is joined with what was told since
    /// (each character from whichever told it last) and it may be written again. Returns what is kept now, when it may
    /// be written.
    pub fn reread(&mut self, kept: Kept) -> Option<Progress> {
        if !kept.writable() {
            return None;
        }
        self.unreadable = false;
        self.progress = join(kept.progress(), std::mem::take(&mut self.progress));
        Some(self.progress.clone())
    }

    /// Write what is kept, unless the file it was read from could not be opened.
    pub fn save(&self, path: &Path) {
        if self.writable() {
            save(path, &self.progress);
        }
    }

    /// Our character's name on the connection in use, once told.
    pub fn me(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Take in an event; true if what is kept changed, or (while the file could not be opened) missions or records
    /// were told at all: each is a chance to read the file again, since a snapshot told unchanged changes nothing.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        let told =
            matches!(e.kind, Some(Kind::Missions(_) | Kind::Records(_))) && self.me.is_some();
        self.take(e) || (self.unreadable && told)
    }

    fn take(&mut self, e: &v1::Event) -> bool {
        match e.kind.as_ref() {
            Some(Kind::SelfIdentity(i)) => self.identified(i.character_id),
            Some(Kind::Missions(m)) => match self.me {
                Some(id) => self.put(id, m),
                None => {
                    self.pending = Some(m.clone());
                    false
                }
            },
            Some(Kind::Records(r)) => match self.me {
                Some(id) => self.put_records(id, r),
                None => {
                    self.pending_records = Some(r.clone());
                    false
                }
            },
            Some(Kind::Actor(a)) if a.kind == ActorKind::Self_ as i32 => {
                a.name.as_deref().is_some_and(|n| self.named(n))
            }
            Some(Kind::SelfNamed(n)) => self.named(&n.name),
            _ => false,
        }
    }

    fn identified(&mut self, id: u64) -> bool {
        if self.me.is_some_and(|k| k != id) {
            // Another character than the one known: its name is told anew. A name told before any key (a capture
            // begun on a connection already open) is of this one, and stays.
            self.name = None;
        }
        self.me = Some(id);
        let missions = self.pending.take().is_some_and(|m| self.put(id, &m));
        let records = self
            .pending_records
            .take()
            .is_some_and(|r| self.put_records(id, &r));
        missions || records
    }

    /// Our character's name: kept with its entry, if it has one (one is made only by what is told of it).
    fn named(&mut self, name: &str) -> bool {
        self.name = Some(name.to_string());
        let Some(id) = self.me.map(|k| k.to_string()) else {
            return false;
        };
        match self.progress.characters.iter_mut().find(|x| x.id == id) {
            Some(c) if c.name != name => {
                c.name = name.to_string();
                true
            }
            _ => false,
        }
    }

    /// `id`'s entry, moved first (made if new).
    fn character(&mut self, id: u64) -> &mut CharacterProgress {
        let key = id.to_string();
        let name = self.name.clone().unwrap_or_default();
        let v = &mut self.progress.characters;
        let mut c = v
            .iter()
            .position(|x| x.id == key)
            .map(|i| v.remove(i))
            .unwrap_or_else(|| CharacterProgress {
                id: key,
                ..Default::default()
            });
        if !name.is_empty() {
            c.name = name;
        }
        v.insert(0, c);
        &mut v[0]
    }

    fn put_records(&mut self, id: u64, r: &v1::Records) -> bool {
        let new = Records::from(r);
        let c = self.character(id);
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

    fn put(&mut self, id: u64, m: &v1::Missions) -> bool {
        let list = |v: &[v1::Mission]| {
            v.iter()
                .map(|x| MissionState {
                    key: x.key,
                    count: x.count,
                    rewarded: x.rewarded,
                })
                .collect()
        };
        let c = self.character(id);
        let old = c.clone();
        *c = CharacterProgress {
            id: old.id.clone(),
            name: old.name.clone(),
            records: old.records.clone(),
            updated: m.t,
            daily: list(&m.daily),
            weekly: list(&m.weekly),
            daily_milestones: m.daily_milestones.clone(),
            weekly_milestones: m.weekly_milestones.clone(),
            daily_reset: m.daily_reset,
            weekly_reset: m.weekly_reset,
        };
        // Told again unchanged on each new connection: not worth saving again.
        let changed = CharacterProgress {
            updated: c.updated,
            ..old.clone()
        } != *c;
        changed || old.updated + 3600.0 < m.t
    }
}

/// What reading the kept file found.
#[derive(Debug, PartialEq)]
pub enum Kept {
    Read(Progress),
    /// No file: nothing kept yet.
    Missing,
    /// Its content did not read (damaged, or of a build that kept characters by name); moved here, if it could be.
    SetAside(Option<std::path::PathBuf>),
    /// It is there but could not be opened: left as it is, and not to be written over.
    Unreadable,
}

impl Kept {
    /// Whether what is kept may be written in its place.
    pub fn writable(&self) -> bool {
        !matches!(self, Kept::Unreadable)
    }

    /// What it holds (nothing, but when read).
    pub fn progress(self) -> Progress {
        match self {
            Kept::Read(p) => p,
            _ => Progress::default(),
        }
    }
}

/// Read what an earlier run kept. A file whose content does not read is set aside as `<name>.bad` and logged; one
/// that cannot be opened at all is left as it is and logged ([`Kept::Unreadable`]: the caller does not write it).
pub fn load(path: &Path) -> Kept {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Kept::Missing,
        Err(e) => {
            crate::log::warn(format_args!(
                "progress: {}: {e}; left as it is and not written over",
                path.display()
            ));
            return Kept::Unreadable;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(p) => Kept::Read(p),
        Err(e) => Kept::SetAside(crate::fs::set_aside(path, "progress", &e)),
    }
}

/// Each character's progress (found by its key) from whichever told it last.
pub fn join(a: Progress, b: Progress) -> Progress {
    let mut all = a.characters;
    for c in b.characters {
        match all.iter().position(|x| x.id == c.id) {
            Some(i) if all[i].updated >= c.updated => {}
            Some(i) => all[i] = c,
            None => all.push(c),
        }
    }
    all.sort_by(|x, y| y.updated.total_cmp(&x.updated));
    Progress { characters: all }
}

/// What became of what was kept when it was to be saved.
#[derive(Debug, PartialEq)]
pub enum Saved {
    Written,
    /// Writing it failed (disk full, no rights …): logged.
    Unwritable,
    /// The file still does not open: not written.
    Unreadable,
    /// The file opens again: what it holds was joined with what is kept, and written.
    Reopened,
}

/// Save `p` to `path`; when the file could not be opened (`writable` false), read it again first and hand what was
/// found to `reread` (the book's [`Book::reread`]), which gives what is kept once it opens. Returns what is kept now.
pub fn keep(
    path: &Path,
    p: Progress,
    writable: bool,
    reread: impl FnOnce(Kept) -> Option<Progress>,
) -> (Progress, Saved) {
    if writable {
        return match try_save(path, &p) {
            Ok(()) => (p, Saved::Written),
            Err(_) => (p, Saved::Unwritable),
        };
    }
    crate::log::info(format_args!("progress: reading {} again", path.display()));
    match reread(load(path)) {
        Some(joined) => match try_save(path, &joined) {
            Ok(()) => (joined, Saved::Reopened),
            Err(_) => (joined, Saved::Unwritable),
        },
        None => (p, Saved::Unreadable),
    }
}

/// Write what is kept (see [`Book::save`] for a book read from a file).
pub fn save(path: &Path, p: &Progress) {
    let _ = try_save(path, p);
}

/// Write what is kept; a failure is logged and returned.
pub fn try_save(path: &Path, p: &Progress) -> std::io::Result<()> {
    let r = serde_json::to_vec(p)
        .map_err(std::io::Error::other)
        .and_then(|b| crate::fs::write_atomic(path, &b));
    if let Err(e) = &r {
        crate::log::warn(format_args!("progress: {}: {e}", path.display()));
    }
    r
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

    /// Whose game it is, by key.
    fn id(character_id: u64) -> v1::Event {
        ev(Kind::SelfIdentity(v1::SelfIdentity {
            t: 0.0,
            character_id,
            realm: 0,
        }))
    }

    fn named(name: &str) -> v1::Event {
        ev(Kind::Actor(v1::Actor {
            id: 1,
            kind: ActorKind::Self_ as i32,
            name: Some(name.into()),
            ..Default::default()
        }))
    }

    fn counts(b: &Book) -> Vec<(&str, &str, u32)> {
        b.progress
            .characters
            .iter()
            .map(|c| (c.id.as_str(), c.name.as_str(), c.daily[0].count))
            .collect()
    }

    #[test]
    fn kept_by_the_characters_key() {
        let mut b = Book::default();
        // The core tells whose game it is before the personal state's missions.
        assert!(!b.event(&id(10)));
        assert!(b.event(&missions(1.0, true, 0)));
        assert!(b.event(&named("甲")));
        assert!(b.event(&missions(2.0, false, 1)));
        // Another character of the account.
        b.event(&id(11));
        assert!(b.event(&missions(3.0, true, 5)));
        assert!(b.event(&named("乙")));
        assert_eq!(counts(&b), [("11", "乙", 5), ("10", "甲", 1)]);
        // Back to the first, told unchanged: kept, not worth saving.
        b.event(&id(10));
        assert!(!b.event(&missions(4.0, true, 1)));
        assert_eq!(counts(&b), [("10", "甲", 1), ("11", "乙", 5)]);
        assert_eq!(b.progress.characters[0].updated, 4.0);
        assert_eq!(b.me(), None);
        // Renamed: the same entry, its name told anew.
        assert!(b.event(&named("丙")));
        assert_eq!(counts(&b), [("10", "丙", 1), ("11", "乙", 5)]);
    }

    #[test]
    fn two_characters_of_one_name_are_kept_apart() {
        let mut b = Book::default();
        b.event(&id(10));
        b.event(&named("甲"));
        b.event(&missions(1.0, true, 1));
        b.event(&id(20));
        b.event(&named("甲"));
        b.event(&missions(2.0, true, 2));
        assert_eq!(counts(&b), [("20", "甲", 2), ("10", "甲", 1)]);
    }

    #[test]
    fn what_is_told_before_the_key_waits_for_it() {
        let mut b = Book::default();
        // A capture begun on a connection already open: a change, then our name, then no key yet.
        assert!(!b.event(&missions(1.0, false, 2)));
        assert!(!b.event(&ev(Kind::SelfNamed(v1::SelfNamed {
            t: 1.5,
            name: "甲".into(),
            job: None
        }))));
        assert!(b.progress.characters.is_empty());
        assert_eq!(b.me(), Some("甲"));
        assert!(b.event(&id(10)));
        // The name told before the key is kept with it.
        assert_eq!(counts(&b), [("10", "甲", 2)]);
        // Another character's key: the name is not carried over.
        b.event(&id(11));
        assert_eq!(b.me(), None);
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
        assert!(b.event(&id(10)));
        assert!(b.event(&records(2.0, false, 2)));
        assert!(!b.event(&records(2.5, false, 2)));
        // The missions told again keep the records.
        b.event(&missions(3.0, false, 1));
        let c = &b.progress.characters[0];
        assert_eq!((c.id.as_str(), c.daily[0].count), ("10", 1));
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
        let p = dir.join("progress.json");
        let mut b = Book::default();
        b.event(&id(10));
        b.event(&missions(1.0, true, 3));
        save(&p, &b.progress);
        assert_eq!(load(&p), Kept::Read(b.progress));
        assert_eq!(load(&dir.join("none.json")), Kept::Missing);
        assert!(!dir.join("none.json.bad").exists());
    }

    #[test]
    fn a_file_that_does_not_read_is_set_aside_not_written_over() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("progress.json");
        // As kept by a build that kept characters by name (no `id`).
        let old = br#"{"characters":[{"name":"x","updated":1,"daily":[],"weekly":[],"dailyMilestones":[],"weeklyMilestones":[],"dailyReset":0,"weeklyReset":0}]}"#;
        std::fs::write(&p, old).unwrap();
        assert_eq!(
            load(&p),
            Kept::SetAside(Some(tmp.path().join("progress.json.bad")))
        );
        assert_eq!(
            std::fs::read(tmp.path().join("progress.json.bad")).unwrap(),
            old
        );
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_left_and_not_written_over() {
        let tmp = tempfile::tempdir().unwrap();
        // A folder in its place: it is there, but does not open as a file.
        let p = tmp.path().join("progress.json");
        std::fs::create_dir(&p).unwrap();
        let b = Book::new(load(&p));
        assert!(!b.writable());
        b.save(&p);
        assert!(p.is_dir());
        assert!(!tmp.path().join("progress.json.bad").exists());
        // Once it reads (here: gone), it is written again.
        std::fs::remove_dir(&p).unwrap();
        let b = Book::new(load(&p));
        b.save(&p);
        assert!(p.is_file());
    }
    #[test]
    fn once_the_file_opens_again_what_it_holds_is_joined_with_what_came_since() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("progress.json");
        let mut kept = Book::default();
        kept.event(&id(20));
        kept.event(&missions(1.0, true, 3));
        std::fs::create_dir(&p).unwrap();
        let mut b = Book::new(load(&p));
        assert!(!b.writable());
        b.event(&id(10));
        b.event(&missions(2.0, true, 1));
        // Still not open: nothing to write.
        assert_eq!(b.reread(load(&p)), None);
        std::fs::remove_dir(&p).unwrap();
        save(&p, &kept.progress);
        let now = b.reread(load(&p)).unwrap();
        assert!(b.writable());
        let mut ids: Vec<_> = now.characters.iter().map(|c| c.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["10", "20"]);
    }

    #[test]
    fn missions_told_while_the_file_cannot_be_opened_still_count_as_a_change() {
        let mut b = Book::new(Kept::Unreadable);
        b.event(&id(10));
        assert!(b.event(&missions(2.0, true, 1)));
        assert!(!b.writable());
    }

    #[test]
    fn kept_is_not_written_while_the_file_does_not_open_then_joined_and_written() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("progress.json");
        let mut on_disk = Book::default();
        on_disk.event(&id(20));
        on_disk.event(&missions(1.0, true, 3));
        std::fs::create_dir(&p).unwrap();
        let mut b = Book::new(load(&p));
        b.event(&id(10));
        assert!(b.event(&missions(2.0, true, 1)));
        let (_, now) = keep(&p, b.progress.clone(), b.writable(), |k| b.reread(k));
        assert_eq!(now, Saved::Unreadable);
        assert!(p.is_dir());
        std::fs::remove_dir(&p).unwrap();
        save(&p, &on_disk.progress);
        let (kept, now) = keep(&p, b.progress.clone(), b.writable(), |k| b.reread(k));
        assert_eq!(now, Saved::Reopened);
        assert_eq!(load(&p), Kept::Read(kept.clone()));
        assert_eq!(kept.characters.len(), 2);
        let (kept, now) = keep(&p, kept, b.writable(), |k| b.reread(k));
        assert_eq!(now, Saved::Written);
        // A file where its folder should be: it cannot be written, and says so.
        std::fs::write(tmp.path().join("blocker"), b"").unwrap();
        let blocked = tmp.path().join("blocker").join("progress.json");
        let (_, now) = keep(&blocked, kept, true, |k| b.reread(k));
        assert_eq!(now, Saved::Unwritable);
    }

    #[test]
    fn while_the_file_does_not_open_a_snapshot_told_again_unchanged_is_a_chance_to_read_it() {
        let mut b = Book::new(Kept::Unreadable);
        b.event(&id(10));
        assert!(b.event(&missions(2.0, true, 1)));
        // The same again: nothing changed, but the file is to be tried again.
        assert!(b.event(&missions(2.0, true, 1)));
        // Once it may be written, unchanged is unchanged.
        b.reread(Kept::Missing);
        assert!(!b.event(&missions(2.0, true, 1)));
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
