//! What the core reads out of the installed game client (names, the tables hits are worked out from,
//! icons), kept by MMK: read once per client update, then from MMK's own cache.
//!
//! - `<dir>/game.pb`: one line with `GameData.version`, then the contract's `GameData`.
//! - `<dir>/icons/<skill|job>/<name>.png`, and `<dir>/icons/stamp` = `GameData.icons_version`.
use crate::mmk_core::{Core, Requests};
use crate::progress::AlterStation;
use crate::{log, tracker, web};
use mmk_proto::Message;
use mmk_proto::v1::{self, request, response};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tauri::AppHandle;

const FILE: &str = "game.pb";

/// The game data of `region`'s installed client: from the cache in `dir` while the client is unchanged (handed to
/// the core), otherwise read by the core (a few seconds) and cached. Game data of another service is refused.
pub fn load(dec: &impl Requests, dir: &Path, region: &str) -> Result<v1::GameData, String> {
    let g = read(dec, dir, region)?;
    of_service(&g, region)?;
    Ok(g)
}

fn read(dec: &impl Requests, dir: &Path, region: &str) -> Result<v1::GameData, String> {
    let path = dir.join(FILE);
    let known = crate::fs::read("game data cache", &path)
        .and_then(|b| {
            Some(String::from_utf8_lossy(&b[..b.iter().position(|&c| c == b'\n')?]).into_owned())
        })
        .unwrap_or_default();
    let game = match dec.call(load_request(known.clone(), region))? {
        response::Kind::GameData(g) => g,
        _ => return Err("core: unexpected answer".into()),
    };
    if game.unchanged {
        if let Some(mut g) = cached(&path, &known) {
            g.icons_version = game.icons_version;
            dec.ask(request::Kind::UseGameData(v1::UseGameData {
                game: Some(g.clone()),
            }))?;
            return Ok(g);
        }
        // The cache went bad since: read it all.
        return match dec.call(load_request(String::new(), region))? {
            response::Kind::GameData(g) => keep(&path, g),
            _ => Err("core: unexpected answer".into()),
        };
    }
    keep(&path, game)
}

/// Asks for the game data of `region`'s client (`region::REGIONS`); `known`: the version of the copy kept, if any.
pub fn load_request(known: String, region: &str) -> request::Kind {
    request::Kind::LoadGameData(v1::LoadGameData {
        client_root: String::new(),
        service: crate::region::to_v1(region) as i32,
        known_version: known,
    })
}

/// Game data read from `region`'s client (`region::REGIONS`), not the other service's.
fn of_service(g: &v1::GameData, region: &str) -> Result<(), String> {
    if g.service() == crate::region::to_v1(region) && g.service() != v1::Region::Unspecified {
        return Ok(());
    }
    Err(format!(
        "the core read the {:?} client, not the {region} one; not used",
        crate::region::of_v1(g.service())
    ))
}

fn keep(path: &Path, game: v1::GameData) -> Result<v1::GameData, String> {
    if !game.version.is_empty() {
        let mut b = format!("{}\n", game.version).into_bytes();
        game.encode(&mut b).map_err(|e| e.to_string())?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        crate::fs::write_atomic(path, &b).map_err(|e| e.to_string())?;
    }
    Ok(game)
}

fn cached(path: &Path, version: &str) -> Option<v1::GameData> {
    let b = crate::fs::read("game data cache", path)?;
    let Some(nl) = b.iter().position(|&c| c == b'\n') else {
        crate::log::warn(format_args!(
            "game data cache: {}: no version line",
            path.display()
        ));
        return None;
    };
    // Another version's cache is not a failure: it is made again.
    (&b[..nl] == version.as_bytes())
        .then(|| {
            v1::GameData::decode(&b[nl + 1..])
                .map_err(|e| {
                    crate::log::warn(format_args!("game data cache: {}: {e}", path.display()))
                })
                .ok()
        })
        .flatten()
}

/// Where the icons are kept.
pub fn icon_dir(dir: &Path) -> PathBuf {
    dir.join("icons")
}

/// The item icons kept drawn in a neutral grey (`Png.dye_unknown`), as a JSON list of icon names, in the icon cache.
const DYE_UNKNOWN: &str = "dye-unknown.json";

/// The icons the core did not give when last asked, as a JSON list of `[IconKind, name]`: asked for again at the next
/// start (the others are current while the stamp is).
const MISSED: &str = "missed.json";

/// The item icons whose colours are not known: dyeable ones the cache holds drawn with no dye (empty: none, or the
/// icons not copied yet).
pub fn dye_unknown_icons(dir: &Path) -> Vec<String> {
    let path = icon_dir(dir).join(DYE_UNKNOWN);
    read_dye_unknown(&path).unwrap_or_else(|e| {
        crate::log::warn(format_args!("icons: {}: {e}", path.display()));
        Vec::new()
    })
}

/// The list written by `extract_icons`. Not there yet (icons not extracted) is an empty list; any other read or
/// parse failure is an error, so the caller logs it instead of passing it off as "no dyed icons".
fn read_dye_unknown(path: &Path) -> Result<Vec<String>, String> {
    let b = match crate::fs::read_file(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_slice(&b).map_err(|e| e.to_string())
}

/// Of `names`, those listed in `missed` (`[IconKind, name]` as kept in [`MISSED`]).
fn still_missing<'a>(
    names: &[(v1::IconKind, &'a str)],
    missed: &[(i32, String)],
) -> Vec<(v1::IconKind, &'a str)> {
    names
        .iter()
        .copied()
        .filter(|(k, n)| missed.iter().any(|(mk, mn)| *mk == *k as i32 && mn == n))
        .collect()
}

/// What the cache's stamp says when it is current: the client's icons (`version`) are the same, and so is every icon
/// asked for (`names`, sorted: a newer app asks for others, or the same number of others), with the dyeable ones drawn
/// with no dye listed. A stamp of any other form (one an older build wrote) is not current: all are asked for again.
fn icons_stamp(version: &str, names: &[(v1::IconKind, &str)]) -> String {
    let mut h = ring::digest::Context::new(&ring::digest::SHA256);
    for (k, n) in names {
        h.update(&(*k as i32).to_le_bytes());
        h.update(n.as_bytes());
        h.update(&[0]);
    }
    let hex: String = h
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("icons 2:{version}:{hex}:dye")
}

/// Copy the client's icons into the cache unless they are current (the core reads them all once: tens of
/// seconds). Returns how many were written.
pub fn extract_icons(dec: &Core, game: &v1::GameData, dir: &Path) -> Result<usize, String> {
    icons_from(dec, game, dir)
}

/// [`extract_icons`], from any core (a test's in place of the real one).
fn icons_from(dec: &impl Requests, game: &v1::GameData, dir: &Path) -> Result<usize, String> {
    let dir = icon_dir(dir);
    let stamp = dir.join("stamp");
    if game.icons_version.is_empty() {
        return Ok(0);
    }
    // The givers of quests and jobs: every portrait the client has for an NPC.
    let portraits: Vec<&str> = game.npc_icons.values().map(String::as_str).collect();
    let mut names: Vec<(v1::IconKind, &str)> = game
        .skill_icons
        .values()
        .map(|n| (v1::IconKind::Skill, n.as_str()))
        .collect();
    names.extend(
        game.job_icons
            .values()
            .map(|n| (v1::IconKind::Job, n.as_str())),
    );
    names.extend(
        game.buff_icons
            .values()
            .map(|n| (v1::IconKind::Buff, n.as_str())),
    );
    names.extend(
        game.rune_icons
            .values()
            .map(|n| (v1::IconKind::Rune, n.as_str())),
    );
    names.extend(
        game.abyss_groups
            .values()
            .filter(|g| !g.icon.is_empty())
            .map(|g| (v1::IconKind::Abyss, g.icon.as_str())),
    );
    names.extend(
        game.raid_groups
            .values()
            .filter(|g| !g.icon.is_empty())
            .map(|g| (v1::IconKind::Raid, g.icon.as_str())),
    );
    names.extend(
        [&game.dimension_hole_icon, &game.summon_circle_icon]
            .into_iter()
            .filter(|n| !n.is_empty())
            .map(|n| (v1::IconKind::Field, n.as_str())),
    );
    for s in &game.barter_shops {
        names.push((v1::IconKind::Npc, s.npc_icon.as_str()));
        names.extend(
            s.products
                .iter()
                .flat_map(|p| [&p.item_icon, &p.price_icon])
                .map(|n| (v1::IconKind::Item, n.as_str())),
        );
    }
    names.extend(portraits.iter().map(|n| (v1::IconKind::Npc, *n)));
    names.extend(
        game.altering_items
            .values()
            .map(|x| (v1::IconKind::Item, x.icon.as_str())),
    );
    names.extend(
        game.altering_facility_icons
            .values()
            .map(|n| (v1::IconKind::Facility, n.as_str())),
    );
    // The character page: what is worn, held and in the wallet.
    names.extend(
        game.equipment_icons
            .values()
            .map(|n| (v1::IconKind::Item, n.as_str())),
    );
    names.extend(
        game.items
            .values()
            .chain(game.moneys.values())
            .map(|x| (item_icon_kind(x), x.icon.as_str())),
    );
    names.extend(
        game.socketables
            .values()
            .map(|x| (socketable_icon_kind(x), x.icon.as_str())),
    );
    names.sort_unstable();
    names.dedup();
    let want = icons_stamp(&game.icons_version, &names);
    let missed_path = dir.join(MISSED);
    let current = crate::fs::read("icon cache", &stamp).is_some_and(|s| s == want.as_bytes());
    // Current: only those the core did not give last time are asked for again (the others are kept).
    let (ask, mut dye_unknown): (Vec<(v1::IconKind, &str)>, Vec<String>) = if current {
        let missed: Vec<(i32, String)> = match crate::fs::read_file(&missed_path) {
            Ok(b) => {
                serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", missed_path.display()))?
            }
            // Written before the stamp, so not there only if taken away since: which were given is not known, so
            // every one is asked for again.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                crate::log::warn(format_args!(
                    "icons: {} is not there; all asked for again",
                    missed_path.display()
                ));
                names
                    .iter()
                    .map(|(k, n)| (*k as i32, n.to_string()))
                    .collect()
            }
            Err(e) => return Err(format!("{}: {e}", missed_path.display())),
        };
        (
            still_missing(&names, &missed),
            read_dye_unknown(&dir.join(DYE_UNKNOWN))?,
        )
    } else {
        (names, Vec::new())
    };
    let mut n = 0;
    // Names no file can have (logged, not asked for), and icons the core did not give (kept in `MISSED`, asked for
    // again at the next start).
    let mut unnamed = 0usize;
    let mut missed: Vec<(i32, String)> = Vec::new();
    let mut why: Vec<String> = Vec::new();
    for (kind, name) in ask {
        let sub = match kind {
            v1::IconKind::Skill => "skill",
            v1::IconKind::Job => "job",
            v1::IconKind::Abyss => "abyss",
            v1::IconKind::Raid => "raid",
            v1::IconKind::Field => "field",
            v1::IconKind::Item => "item",
            v1::IconKind::Npc => "npc",
            v1::IconKind::Buff => "buff",
            v1::IconKind::Rune => "rune",
            v1::IconKind::Facility => "facility",
            // Every icon above is asked for with its kind; one that comes without is told and left out, not a
            // reason to stop the others.
            v1::IconKind::Unspecified => {
                crate::log::warn(format_args!("icons: {name}: no kind; not asked for"));
                continue;
            }
        };
        // Only names a file can have (they come from the client).
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.')
            || name.contains("..")
        {
            unnamed += 1;
            continue;
        }
        match dec.call(request::Kind::GetIcon(v1::GetIcon {
            kind: kind as i32,
            name: name.into(),
            ..Default::default()
        })) {
            Ok(response::Kind::Png(p)) => {
                std::fs::create_dir_all(dir.join(sub)).map_err(|e| e.to_string())?;
                std::fs::write(dir.join(sub).join(format!("{name}.png")), p.data)
                    .map_err(|e| e.to_string())?;
                if p.dye_unknown && !dye_unknown.iter().any(|d| d == name) {
                    dye_unknown.push(name.to_string());
                }
                n += 1;
            }
            Ok(_) => {
                missed.push((kind as i32, name.to_string()));
                why.push(format!("{sub}/{name}: not an image"));
            }
            Err(e) => {
                missed.push((kind as i32, name.to_string()));
                why.push(format!("{sub}/{name}: {e}"));
            }
        }
    }
    if unnamed > 0 {
        crate::log::warn(format_args!(
            "icons: {unnamed} names are not file names; not asked for"
        ));
    }
    if !missed.is_empty() {
        crate::log::warn(format_args!(
            "icons: {} not given (asked for again at the next start); first: {}",
            missed.len(),
            why.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
        ));
    }
    let list = serde_json::to_vec(&dye_unknown).map_err(|e| e.to_string())?;
    crate::fs::write_atomic(&dir.join(DYE_UNKNOWN), &list).map_err(|e| e.to_string())?;
    let list = serde_json::to_vec(&missed).map_err(|e| e.to_string())?;
    crate::fs::write_atomic(&missed_path, &list).map_err(|e| e.to_string())?;
    // Written last: a run cut short before here copies them all again.
    std::fs::write(&stamp, &want).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Names as the UI reads them (`game_names`).
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GameNames {
    pub skills: HashMap<u32, String>,
    pub monsters: HashMap<u32, String>,
    pub jobs: HashMap<u32, String>,
    pub companions: HashMap<u32, String>,
    pub pets: HashMap<u32, String>,
    /// Zone names by zone key.
    pub zones: HashMap<u32, String>,
    /// Skill button ("1".."6") by skill key, for skills that sit on one.
    pub slots: HashMap<u32, String>,
    /// Icon name (`icon://localhost/skill/<name>.png`) by skill key.
    pub skill_icons: HashMap<u32, String>,
    /// Icon name (`icon://localhost/job/<name>.png`) by job key.
    pub job_icons: HashMap<u32, String>,
    /// Names of all status effects, by Status effect key.
    pub buffs: HashMap<u32, String>,
    /// Status effects whose icon the game hides (`GameData.hidden_buffs`), by key.
    pub hidden_buffs: Vec<u32>,
    /// Daily and weekly missions by mission key.
    pub missions: HashMap<u32, MissionEntry>,
    /// Abyss dungeon seasons' names by key.
    pub abyss_seasons: HashMap<u32, String>,
    /// Raid groups (one boss, all its difficulties) by key.
    pub raid_groups: HashMap<u32, RaidGroupInfo>,
    /// Raids (a boss at one difficulty) by key.
    pub raids: HashMap<u32, RaidInfo>,
    /// Abyss dungeon groups (one place of a season, at every tier) by key.
    pub abyss_groups: HashMap<u32, AbyssGroupInfo>,
    /// Abyss dungeons (a group at one tier, party or solo) by key.
    pub abyss_dungeons: HashMap<u32, AbyssStageInfo>,
    /// When each abyss season runs, a week at a time, earliest first.
    pub abyss_schedules: Vec<AbyssSchedule>,
    /// When each raid rotation runs, a week at a time, earliest first.
    pub raid_schedules: Vec<RaidRotation>,
    /// Limits of black hole entries, once read.
    pub dimension_hole: Option<DimensionHoleLimits>,
    /// Summoning barrier rewards a character can hold (0: not read).
    pub summon_circle_max_rewards: u32,
    /// Abyss difficulties by tier (`AbyssStageInfo.tier`).
    pub abyss_difficulties: HashMap<u32, AbyssDifficulty>,
    /// Icons of black holes and summoning barriers: icon `field/<name>.png` (empty: none).
    pub dimension_hole_icon: String,
    pub summon_circle_icon: String,
    /// Part-time jobs by quest (`ArbeitJobState.quest`).
    pub arbeits: HashMap<u64, ArbeitInfo>,
    /// How often the job board is renewed (minutes; 0: not known).
    pub arbeit_renew_minutes: u32,
    /// NPC names as the game shows them, by internal name (`ArbeitJobState.npc`).
    pub npcs: HashMap<String, String>,
    /// Where the NPCs who give part-time jobs and the moon gates they name stand, by internal name.
    pub place_spots: HashMap<String, PlaceSpot>,
    /// Barter shops and what they sell.
    pub barter_shops: Vec<BarterShop>,
    /// The client's icons as they were read (`GameData.icons_version`): another client (the other service, or this
    /// one updated) may hold another image under the same icon name, so icon URLs carry it and none is kept from
    /// before.
    pub icons_version: String,
    /// Icon name (`icon://localhost/buff/<name>.png`) by status effect key.
    pub buff_icons: HashMap<u32, String>,
    /// Icon name (`icon://localhost/rune/<name>.png`) by status effect key, for the effects a rune puts on.
    pub rune_icons: HashMap<u32, String>,
    /// What the altering facilities make, by `AlterStationWork.item`.
    pub altering_items: HashMap<u32, AlteringItem>,
    /// The altering facilities' names as the game shows them, by `AlterStation` (missing: not known).
    #[cfg_attr(test, ts(type = "Partial<Record<AlterStation, string>>"))]
    pub altering_facilities: HashMap<AlterStation, String>,
    /// The altering facilities' icons (`icon://localhost/facility/<name>.png`), by `AlterStation` (missing: none read).
    #[cfg_attr(test, ts(type = "Partial<Record<AlterStation, string>>"))]
    pub altering_facility_icons: HashMap<AlterStation, String>,
    /// Words in a quest's text as the game shows them, by the marker's kind and the argument that names it
    /// (`v1::QuestWord`). Read by the rules here only, not sent to the UI.
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub quest_words: HashMap<(v1::QuestWordKind, String), String>,
    /// The side quests' categories (`Epic`, `Guide`, …), by `QuestState.name`.
    pub quest_categories: HashMap<String, String>,
    /// Equipment names by item key.
    pub equipment: HashMap<u32, String>,
    /// Equipment icons (`IconKind::Item`) by item key; missing: none read.
    pub equipment_icons: HashMap<u32, String>,
    /// Every consumable (`ItemStockState.key`): its name and icon.
    pub items: HashMap<u32, ItemLabel>,
    /// The moneys (`MoneyStockState.money`): name and icon.
    pub moneys: HashMap<u32, ItemLabel>,
    /// The client's own words for the app's labels, by term id (`GameData.ui_terms`).
    pub ui_terms: HashMap<String, String>,
    /// How each item is made (`GameData.recipes`), by the item's key: the ways to make it (missing: not made).
    pub recipes: HashMap<u32, Vec<Recipe>>,
    /// Gems and runes (`Gear.socketKeys`, `Gear.runeKey`, `SocketableStock.key`) by key.
    pub socketables: HashMap<u32, Socketable>,
    /// The kinds of game data whose entries' start times (when they open) were not all read, by kind
    /// (`GameData.unread_start_rows`: `raid_schedule`, `shop_product`, …): how many. An official build left those
    /// entries out, a local build kept them.
    pub unread_start_rows: HashMap<String, u32>,
}

/// One way to make an item: what it takes, and how many it gives.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    /// What it takes: item key and amount.
    pub ingredients: Vec<RecipeIngredient>,
    /// How many one making gives.
    pub amount: u32,
    /// The altering facility (`AlterStation` number) it is made at; 0: crafting.
    pub facility: u32,
    /// Seconds since 1970 it can be made from (0: always).
    pub start: f64,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RecipeIngredient {
    pub key: u32,
    pub amount: u32,
}

/// An item's or a money's name and icon.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ItemLabel {
    /// As the game shows it ('': not known).
    pub name: String,
    /// Its icon ('': none), of the kind `rune` says: a rune's (`IconKind::Rune`) or else an item's.
    pub icon: String,
    pub rune: bool,
    /// Its rarity (`unknown`: not told).
    pub rarity: Rarity,
}

/// An item's rarity, lowest first (the game's own order).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Rarity {
    #[default]
    Unknown,
    Common,
    Uncommon,
    Rare,
    Elite,
    Epic,
    Legendary,
    Mythic,
    Unique,
}

impl From<v1::Rarity> for Rarity {
    fn from(r: v1::Rarity) -> Self {
        use v1::Rarity as R;
        match r {
            R::Unspecified => Self::Unknown,
            R::Common => Self::Common,
            R::Uncommon => Self::Uncommon,
            R::Rare => Self::Rare,
            R::Elite => Self::Elite,
            R::Epic => Self::Epic,
            R::Legendary => Self::Legendary,
            R::Mythic => Self::Mythic,
            R::Unique => Self::Unique,
        }
    }
}

impl From<&v1::ItemLabel> for ItemLabel {
    fn from(x: &v1::ItemLabel) -> Self {
        Self {
            name: x.name.clone(),
            icon: x.icon.clone(),
            rune: item_icon_kind(x) == v1::IconKind::Rune,
            rarity: x.rarity().into(),
        }
    }
}

/// Where an item's icon is kept: with the runes, or the items.
fn item_icon_kind(x: &v1::ItemLabel) -> v1::IconKind {
    if x.icon_kind() == v1::IconKind::Rune {
        v1::IconKind::Rune
    } else {
        v1::IconKind::Item
    }
}

/// Which kind of icon a socketable's is.
fn socketable_icon_kind(x: &v1::Socketable) -> v1::IconKind {
    if x.icon_kind() == v1::IconKind::Rune {
        v1::IconKind::Rune
    } else {
        v1::IconKind::Item
    }
}

/// What a gem's, a rune's or an enchantment's effect does to damage, where that is worked out.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum GearEffectKind {
    /// Shown as words only.
    #[default]
    Text,
    Attack,
    AttackFlat,
    Damage,
    Final,
    CritRate,
    CritDamage,
    PowerfulDamage,
    RapidDamage,
}

impl From<v1::GearEffectKind> for GearEffectKind {
    fn from(k: v1::GearEffectKind) -> Self {
        use v1::GearEffectKind as K;
        match k {
            K::GearEffectUnspecified => Self::Text,
            K::GearEffectAttack => Self::Attack,
            K::GearEffectAttackFlat => Self::AttackFlat,
            K::GearEffectDamage => Self::Damage,
            K::GearEffectFinal => Self::Final,
            K::GearEffectCritRate => Self::CritRate,
            K::GearEffectCritDamage => Self::CritDamage,
            K::GearEffectPowerfulDamage => Self::PowerfulDamage,
            K::GearEffectRapidDamage => Self::RapidDamage,
        }
    }
}

/// One effect, as the game words it, and what it does to damage where known.
#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GearEffect {
    pub text: String,
    pub kind: GearEffectKind,
    /// A share (0.02: 2%), or attack power for `attackFlat`.
    pub value: f64,
}

impl From<&v1::GearEffect> for GearEffect {
    fn from(e: &v1::GearEffect) -> Self {
        Self {
            text: e.text.clone(),
            kind: e.kind().into(),
            value: e.value,
        }
    }
}

/// A gem or a rune that can be set into an item.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Socketable {
    /// As the game shows it ('': not known).
    pub name: String,
    /// Its icon ('': none), of the kind `rune` says.
    pub icon: String,
    pub rune: bool,
    /// Its rarity (`unknown`: not read, or one the contract has no value for).
    pub rarity: Rarity,
    pub effects: Vec<GearEffect>,
}

impl From<&v1::Socketable> for Socketable {
    fn from(x: &v1::Socketable) -> Self {
        Self {
            name: x.name.clone(),
            icon: x.icon.clone(),
            rune: socketable_icon_kind(x) == v1::IconKind::Rune,
            rarity: x.rarity().into(),
            effects: x.effects.iter().map(GearEffect::from).collect(),
        }
    }
}

/// What an altering facility makes.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AlteringItem {
    /// As the game shows it ('': not known).
    pub name: String,
    /// Its icon (`IconKind::Item`; '': none).
    pub icon: String,
}

/// One NPC's barter shop.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct BarterShop {
    /// Tells the shop apart (the game's key); the page keeps which ones it follows by it.
    pub key: u32,
    pub npc: String,
    pub name: String,
    pub cycle: BarterCycle,
    /// The area it is in, by name and by the client's key ('' for both: not known).
    pub region: String,
    pub region_key: String,
    /// The merchant's portrait (an icon name, `IconKind::Npc`).
    pub npc_icon: String,
    pub products: Vec<BarterProduct>,
}

/// How often a barter shop's stock comes back.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub enum BarterCycle {
    #[default]
    Unknown,
    Daily,
    Weekly,
}

/// Who a purchase limit counts for.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub enum BarterScope {
    #[default]
    Unknown,
    Character,
    Account,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct BarterProduct {
    /// As in `BarterPurchaseState.product`.
    pub key: u32,
    /// What is got (empty: name not known) and how many.
    pub item: String,
    pub amount: u32,
    /// What is paid: how many of what.
    pub price: u32,
    pub price_item: String,
    /// Times it can be bought in a cycle (0: no limit).
    pub limit: u32,
    pub scope: BarterScope,
    /// Icon names (`IconKind::Item`) of what is got and what is paid.
    pub item_icon: String,
    pub price_icon: String,
    /// What is paid, to match with what is held: the item's key (0: not an item), or the money as its 1-based row
    /// (0: not money).
    pub price_key: u32,
    pub price_money: u32,
    /// When it is on sale (Unix seconds; 0: no start or no end).
    pub start: f64,
    pub end: f64,
    /// Can be bought only on a condition that is not checked.
    pub conditional: bool,
}

/// A part-time job as the client describes it.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct ArbeitInfo {
    /// As the game shows it (it may hold the game's own `$...$` markers).
    pub title: String,
    /// Who gives it.
    pub npc: String,
    /// Where.
    pub place: String,
    pub kind: ArbeitKind,
    pub difficulty: PartTimeLevel,
    /// What it is about (empty for some).
    pub reward: String,
}

/// A fixed place in a field zone (metres on the zone's plane, as `PlaceBook.at` is).
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlaceSpot {
    /// Zone key (`Character.zone`).
    pub zone: u32,
    pub x: f32,
    pub y: f32,
    /// A moon gate, not a person: a job's place in another zone is counted through them (`quests.ts`).
    pub gate: bool,
}

/// The places known and where we stand (`place_spots` command).
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlaceBook {
    pub spots: HashMap<String, PlaceSpot>,
    /// Our own place (none until the zone tells it).
    pub at: Option<Standing>,
}

/// Where our own character stands: the zone's key and the metres on its plane.
#[derive(Default, Debug, Clone, Copy, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub zone: u32,
    pub x: f32,
    pub y: f32,
}

/// A part-time job's kind (`dayOfWeek`: offered on given days of the week).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub enum ArbeitKind {
    #[default]
    Unknown,
    Basic,
    DayOfWeek,
    Special,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub enum PartTimeLevel {
    #[default]
    Unknown,
    Easy,
    Normal,
    Hard,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssDifficulty {
    /// As the game shows it.
    pub name: String,
    /// The color the game shows it in ("#RRGGBB").
    pub color: String,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssGroupInfo {
    pub name: String,
    /// As in `abyss_seasons`.
    pub season: u32,
    /// Its boss thumbnail: icon `abyss/<icon>.png` (empty: none).
    pub icon: String,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssStageInfo {
    /// As in `abyss_groups`.
    pub group: u32,
    /// Its tier, as the client numbers it (higher is harder).
    pub tier: u32,
    pub solo: bool,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AbyssSchedule {
    pub season: u32,
    /// When it runs (Unix seconds).
    pub start: f64,
    pub end: f64,
    /// The groups open in it.
    pub groups: Vec<u32>,
    /// Cycle rewards a character can take in it.
    pub max_weekly_rewards: u32,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RaidRotation {
    /// When it runs (Unix seconds).
    pub start: f64,
    pub end: f64,
    /// The raid groups open in it.
    pub groups: Vec<u32>,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DimensionHoleLimits {
    pub max_daily: u32,
    pub max_weekly: u32,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RaidGroupInfo {
    pub name: String,
    /// Rewards a character can take from its raids in one schedule, before extra ones.
    pub max_rewards: u32,
    /// Its boss thumbnail: icon `raid/<icon>.png` (empty: none).
    pub icon: String,
}

#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RaidInfo {
    pub group: u32,
    pub difficulty: String,
}

/// A daily or weekly mission as the client describes it.
#[derive(Default, Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct MissionEntry {
    pub title: String,
    pub description: String,
    /// Count at which it is done.
    pub goal: u32,
    /// The membership it needs (membership key, as in `Records::memberships`; 0: none) and its name.
    pub membership: u32,
    pub membership_name: String,
    /// When it is open (Unix seconds; 0: no bound): the game shows only a mission open now.
    pub start: f64,
    pub end: f64,
}

/// The places the core ships with (`GameData.place_spots`), as the app keeps them: what the pages are given and what
/// learned places are checked against both come from here.
pub fn shipped_places(g: &v1::GameData) -> HashMap<String, PlaceSpot> {
    g.place_spots
        .iter()
        .map(|(k, p)| {
            (
                k.clone(),
                PlaceSpot {
                    zone: p.zone,
                    x: p.x,
                    y: p.y,
                    gate: p.gate,
                },
            )
        })
        .collect()
}

impl From<&v1::GameData> for GameNames {
    fn from(g: &v1::GameData) -> Self {
        let m = |m: &BTreeMap<u32, String>| unordered(m);
        Self {
            skills: m(&g.skills),
            monsters: m(&g.monsters),
            jobs: m(&g.jobs),
            companions: m(&g.companions),
            pets: m(&g.pets),
            zones: m(&g.zones),
            slots: m(&g.slots),
            skill_icons: m(&g.skill_icons),
            job_icons: m(&g.job_icons),
            buffs: m(&g.buffs),
            hidden_buffs: g.hidden_buffs.clone(),
            missions: g
                .missions
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        MissionEntry {
                            title: x.title.clone(),
                            description: x.description.clone(),
                            goal: x.goal,
                            membership: x.membership,
                            membership_name: x.membership_name.clone(),
                            start: x.start,
                            end: x.end,
                        },
                    )
                })
                .collect(),
            abyss_seasons: m(&g.abyss_seasons),
            raid_groups: g
                .raid_groups
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        RaidGroupInfo {
                            name: x.name.clone(),
                            max_rewards: x.max_rewards,
                            icon: x.icon.clone(),
                        },
                    )
                })
                .collect(),
            raids: g
                .raids
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        RaidInfo {
                            group: x.group,
                            difficulty: x.difficulty.clone(),
                        },
                    )
                })
                .collect(),
            abyss_groups: g
                .abyss_groups
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        AbyssGroupInfo {
                            name: x.name.clone(),
                            season: x.season,
                            icon: x.icon.clone(),
                        },
                    )
                })
                .collect(),
            abyss_dungeons: g
                .abyss_dungeons
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        AbyssStageInfo {
                            group: x.group,
                            tier: x.tier,
                            solo: x.solo,
                        },
                    )
                })
                .collect(),
            abyss_schedules: g
                .abyss_schedules
                .iter()
                .map(|s| AbyssSchedule {
                    season: s.season,
                    start: s.start,
                    end: s.end,
                    groups: s.groups.clone(),
                    max_weekly_rewards: s.max_weekly_rewards,
                })
                .collect(),
            raid_schedules: g
                .raid_schedules
                .iter()
                .map(|s| RaidRotation {
                    start: s.start,
                    end: s.end,
                    groups: s.groups.clone(),
                })
                .collect(),
            dimension_hole: g.dimension_hole.map(|d| DimensionHoleLimits {
                max_daily: d.max_daily,
                max_weekly: d.max_weekly,
            }),
            summon_circle_max_rewards: g.summon_circle_max_rewards,
            dimension_hole_icon: g.dimension_hole_icon.clone(),
            summon_circle_icon: g.summon_circle_icon.clone(),
            abyss_difficulties: g
                .abyss_difficulties
                .iter()
                .map(|(k, d)| {
                    (
                        *k,
                        AbyssDifficulty {
                            name: d.name.clone(),
                            color: d.color.clone(),
                        },
                    )
                })
                .collect(),
            arbeits: g
                .arbeits
                .iter()
                .map(|(k, a)| (*k, ArbeitInfo::from(a)))
                .collect(),
            arbeit_renew_minutes: g.arbeit_renew_minutes,
            npcs: unordered(&g.npcs),
            place_spots: shipped_places(g),
            buff_icons: m(&g.buff_icons),
            rune_icons: m(&g.rune_icons),
            equipment: m(&g.equipment),
            equipment_icons: m(&g.equipment_icons),
            items: g
                .items
                .iter()
                .map(|(k, x)| (*k, ItemLabel::from(x)))
                .collect(),
            moneys: g
                .moneys
                .iter()
                .map(|(k, x)| (*k, ItemLabel::from(x)))
                .collect(),
            socketables: g
                .socketables
                .iter()
                .map(|(k, x)| (*k, Socketable::from(x)))
                .collect(),
            barter_shops: g
                .barter_shops
                .iter()
                .map(|s| BarterShop {
                    key: s.key,
                    region: s.region.clone(),
                    region_key: s.region_key.clone(),
                    npc_icon: s.npc_icon.clone(),
                    npc: s.npc.clone(),
                    name: s.name.clone(),
                    cycle: match s.cycle() {
                        v1::BarterCycle::Daily => BarterCycle::Daily,
                        v1::BarterCycle::Weekly => BarterCycle::Weekly,
                        v1::BarterCycle::Unspecified => BarterCycle::Unknown,
                    },
                    products: s
                        .products
                        .iter()
                        .map(|p| BarterProduct {
                            key: p.key,
                            item: p.item.clone(),
                            amount: p.amount,
                            price: p.price,
                            price_item: p.price_item.clone(),
                            limit: p.limit,
                            scope: match p.scope() {
                                v1::BarterScope::Character => BarterScope::Character,
                                v1::BarterScope::Account => BarterScope::Account,
                                v1::BarterScope::Unspecified => BarterScope::Unknown,
                            },
                            item_icon: p.item_icon.clone(),
                            price_icon: p.price_icon.clone(),
                            price_key: p.price_key,
                            price_money: p.price_money,
                            start: p.start,
                            end: p.end,
                            conditional: p.conditional,
                        })
                        .collect(),
                })
                .collect(),
            icons_version: g.icons_version.clone(),
            altering_items: g
                .altering_items
                .iter()
                .map(|(k, x)| {
                    (
                        *k,
                        AlteringItem {
                            name: x.name.clone(),
                            icon: x.icon.clone(),
                        },
                    )
                })
                .collect(),
            altering_facilities: by_facility(&g.altering_facilities),
            altering_facility_icons: by_facility(&g.altering_facility_icons),
            quest_words: quest_words(&g.quest_words),
            quest_categories: unordered(&g.quest_categories),
            ui_terms: unordered(&g.ui_terms),
            recipes: g
                .recipes
                .iter()
                .map(|(k, l)| {
                    let list = l
                        .recipes
                        .iter()
                        .map(|r| Recipe {
                            ingredients: r
                                .ingredients
                                .iter()
                                .map(|i| RecipeIngredient {
                                    key: i.key,
                                    amount: i.amount,
                                })
                                .collect(),
                            amount: r.r#yield,
                            facility: r.facility,
                            start: r.start,
                        })
                        .collect();
                    (*k, list)
                })
                .collect(),
            unread_start_rows: unread_start_rows(&g.unread_starts),
        }
    }
}

/// Quest words by (kind, id). A kind this build does not know is left out (logged): its markers are then told
/// unknown (`rules::Drift`).
fn quest_words(words: &[v1::QuestWord]) -> HashMap<(v1::QuestWordKind, String), String> {
    let mut out = HashMap::new();
    let mut unknown = BTreeMap::<i32, usize>::new();
    for w in words {
        match v1::QuestWordKind::try_from(w.kind) {
            Ok(k) if k != v1::QuestWordKind::Unspecified => {
                out.insert((k, w.id.clone()), w.word.clone());
            }
            _ => *unknown.entry(w.kind).or_default() += 1,
        }
    }
    if !unknown.is_empty() {
        crate::log::warn(format_args!(
            "game data: quest words of kinds this build does not know, left out (kind: count): {unknown:?}"
        ));
    }
    out
}

/// Rows whose opening time was not read, by kind: keyed as before contract 1.22 (the kind's name in snake case,
/// `raid_schedule`, …) until the status bar takes the kinds themselves. A kind this build does not know (or none)
/// is `unknown_<value>`, each its own (the status bar counts those as "other"), and logged.
fn unread_start_rows(starts: &[v1::UnreadStart]) -> HashMap<String, u32> {
    let mut out = HashMap::<String, u32>::new();
    for u in starts {
        let key = match v1::UnreadKind::try_from(u.kind) {
            Ok(k) if k != v1::UnreadKind::Unspecified => k
                .as_str_name()
                .trim_start_matches("UNREAD_KIND_")
                .to_ascii_lowercase(),
            _ => {
                crate::log::warn(format_args!(
                    "game data: {} rows of an unread kind this build does not know ({})",
                    u.rows, u.kind
                ));
                format!("unknown_{}", u.kind)
            }
        };
        *out.entry(key).or_default() += u.rows;
    }
    out
}

/// The contract's maps are ordered (mmk-proto writes BTreeMap); the app's own are not, and need not be.
fn unordered<K: Clone + Eq + std::hash::Hash, V: Clone>(m: &BTreeMap<K, V>) -> HashMap<K, V> {
    m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// A map by v1::AlterStation number as one by AlterStation, those not known left out.
fn by_facility(m: &BTreeMap<u32, String>) -> HashMap<AlterStation, String> {
    m.iter()
        .filter_map(|(k, v)| {
            Some((
                AlterStation::from_proto(v1::AlterStation::try_from(*k as i32).ok()?),
                v.clone(),
            ))
        })
        .filter(|(f, _)| *f != AlterStation::Unknown)
        .collect()
}

impl From<&v1::ArbeitInfo> for ArbeitInfo {
    fn from(a: &v1::ArbeitInfo) -> Self {
        let kind = match a.kind() {
            v1::ArbeitKind::Basic => ArbeitKind::Basic,
            v1::ArbeitKind::DayOfWeek => ArbeitKind::DayOfWeek,
            v1::ArbeitKind::Special => ArbeitKind::Special,
            v1::ArbeitKind::Unspecified => ArbeitKind::Unknown,
        };
        let difficulty = match a.difficulty() {
            v1::PartTimeLevel::Easy => PartTimeLevel::Easy,
            v1::PartTimeLevel::Normal => PartTimeLevel::Normal,
            v1::PartTimeLevel::Hard => PartTimeLevel::Hard,
            v1::PartTimeLevel::Unspecified => PartTimeLevel::Unknown,
        };
        ArbeitInfo {
            title: a.title.clone(),
            npc: a.npc.clone(),
            place: a.place.clone(),
            kind,
            difficulty,
            reward: a.reward.clone(),
        }
    }
}

/// The game data and the UI's copy of its names.
pub struct Game {
    pub data: v1::GameData,
    pub names: GameNames,
}

impl From<v1::GameData> for Game {
    fn from(data: v1::GameData) -> Self {
        Self {
            names: GameNames::from(&data),
            data,
        }
    }
}

// ---------- in the app ----------

pub(crate) fn load_game(
    app: AppHandle,
    slot: Arc<OnceLock<Arc<Game>>>,
    dir: PathBuf,
    region: &'static str,
    icons: Arc<AtomicBool>,
    tracker: Arc<Mutex<tracker::Tracker>>,
) {
    std::thread::spawn(move || {
        let Some(dec) = crate::mmk_core::get() else {
            return;
        };
        let g = match load(&*dec, &dir, region) {
            Ok(g) => g,
            Err(e) => return log::warn(format_args!("game data ({region}): {e}")),
        };
        if let Some(c) = &g.calc
            && let Some(r) = &c.rules
        {
            let unknown = mmk_meter::calc::unknown_notes(r);
            if !unknown.is_empty() {
                log::warn(format_args!(
                    "game data: calculation notes this build does not know (shown as such): {unknown:?}"
                ));
            }
        }
        {
            let mut t = tracker.lock();
            t.use_game(&g);
            // What was seen of the places is kept per service, beside the game data.
            t.character.places.attach(
                dir.join(format!("places-{region}.json")),
                shipped_places(&g),
            );
        }
        let game = Arc::new(Game::from(g));
        let _ = slot.set(game.clone());
        web::emit(&app, "names", ());
        // A one-off copy per client update.
        match extract_icons(&dec, &game.data, &dir) {
            Ok(_) => {
                icons.store(true, Ordering::Relaxed);
                web::emit(&app, "icons", ());
            }
            Err(e) => log::warn(format_args!("icons: {e}")),
        }
    });
}

/// Where the game data is cached, icons included ([`game`]); set once at start.
pub(crate) static GAME_DIR: OnceLock<PathBuf> = OnceLock::new();

/// `<skill|job|abyss|raid|field|item|npc|buff|rune|facility>/<name>.png` from the icon cache.
pub(crate) fn icon_bytes(path: &str) -> Option<Vec<u8>> {
    let path = path.trim_start_matches('/');
    let ok = path.split('/').count() == 2
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_/.".contains(&c))
        && !path.contains("..");
    if !ok {
        return None;
    }
    let file = icon_dir(GAME_DIR.get()?).join(path);
    crate::fs::read("icon", &file).or_else(|| dyed_icon(path, &file))
}

/// An item's icon as dyed (`item/<icon>.<dye>.png`, see [`crate::character::dye_name`]): made by the core when first
/// asked for, then kept with the others.
fn dyed_icon(path: &str, file: &Path) -> Option<Vec<u8>> {
    let stem = path.strip_prefix("item/")?.strip_suffix(".png")?;
    let (name, dye) = stem.rsplit_once('.')?;
    let dye = crate::character::dye_of(dye)?;
    let dec = crate::mmk_core::get()?;
    let response::Kind::Png(p) = dec
        .call(request::Kind::GetIcon(v1::GetIcon {
            kind: v1::IconKind::Item as i32,
            name: name.into(),
            dye,
        }))
        .ok()?
    else {
        return None;
    };
    crate::fs::logged(
        "icon cache",
        file,
        std::fs::create_dir_all(file.parent()?).and_then(|_| std::fs::write(file, &p.data)),
    );
    Some(p.data)
}

/// icon://localhost/<skill|job|abyss|raid|field|item|npc|buff|rune|facility>/<name>.png, from the icon cache.
pub(crate) fn icon_response(path: &str) -> tauri::http::Response<Vec<u8>> {
    match icon_bytes(path) {
        Some(body) => tauri::http::Response::builder()
            .header("Content-Type", "image/png")
            .header("Cache-Control", "max-age=86400")
            .body(body)
            .unwrap(),
        None => tauri::http::Response::builder()
            .status(404)
            .body(Vec::new())
            .unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_moon_gate_stays_a_moon_gate_for_the_pages() {
        let spot = |gate| v1::PlaceSpot {
            zone: 1,
            x: 2.0,
            y: 3.0,
            gate,
        };
        let g = v1::GameData {
            place_spots: [
                ("Gate".to_string(), spot(true)),
                ("Giver".to_string(), spot(false)),
            ]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let n = GameNames::from(&g);
        assert!(n.place_spots["Gate"].gate && !n.place_spots["Giver"].gate);
        let s = shipped_places(&g);
        assert!(s["Gate"].gate && !s["Giver"].gate);
        assert_eq!((s["Gate"].zone, s["Gate"].x, s["Gate"].y), (1, 2.0, 3.0));
    }

    #[test]
    fn game_data_is_asked_for_and_taken_from_the_service_followed() {
        for (region, r) in [("tw", v1::Region::Tw), ("jp", v1::Region::Jp)] {
            let request::Kind::LoadGameData(l) = load_request("v9".into(), region) else {
                panic!()
            };
            assert_eq!((l.service(), l.known_version.as_str()), (r, "v9"));
            let g = v1::GameData {
                service: r as i32,
                ..Default::default()
            };
            assert_eq!(of_service(&g, region), Ok(()));
        }
        let tw = v1::GameData {
            service: v1::Region::Tw as i32,
            ..Default::default()
        };
        assert!(of_service(&tw, "jp").is_err());
        assert!(of_service(&v1::GameData::default(), "tw").is_err());
        // No service told, for one not known: not taken as a match.
        assert!(of_service(&v1::GameData::default(), "kr").is_err());
    }

    /// A core that answers LoadGameData with `0` and acks the rest.
    struct Answers(v1::GameData);

    impl Requests for Answers {
        fn call(&self, k: request::Kind) -> Result<response::Kind, String> {
            Ok(match k {
                request::Kind::LoadGameData(_) => response::Kind::GameData(self.0.clone()),
                _ => response::Kind::Ack(Default::default()),
            })
        }
    }

    #[test]
    fn game_data_of_another_service_is_not_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let of = |r: v1::Region| {
            Answers(v1::GameData {
                version: "v1".into(),
                service: r as i32,
                ..Default::default()
            })
        };
        let g = load(&of(v1::Region::Tw), dir.path(), "tw").unwrap();
        assert_eq!(g.service(), v1::Region::Tw);
        let e = load(&of(v1::Region::Jp), dir.path(), "tw").unwrap_err();
        assert!(e.contains("not the tw one"), "{e}");
    }

    #[test]
    fn quest_words_are_kept_by_kind_and_id_and_kinds_not_known_left_out() {
        use v1::QuestWordKind as K;
        let w = |kind: i32, id: &str, word: &str| v1::QuestWord {
            kind,
            id: id.into(),
            word: word.into(),
        };
        let got = quest_words(&[
            w(K::World as i32, "1", "a"),
            w(K::FakeItem as i32, "1", "b"),
            w(K::Item as i32, "2", "c"),
            w(K::Unspecified as i32, "3", "d"),
            w(99, "4", "e"),
        ]);
        assert_eq!(
            got,
            [
                ((K::World, "1".to_string()), "a".to_string()),
                ((K::FakeItem, "1".to_string()), "b".to_string()),
                ((K::Item, "2".to_string()), "c".to_string()),
            ]
            .into()
        );
    }

    #[test]
    fn unread_rows_are_keyed_by_kind_and_kinds_not_known_do_not_take_each_others_place() {
        use v1::UnreadKind as K;
        let u = |kind: i32, rows| v1::UnreadStart { kind, rows };
        let got = unread_start_rows(&[
            u(K::Pet as i32, 2),
            u(K::ShopProduct as i32, 1),
            u(K::ShopProduct as i32, 4),
            u(98, 3),
            u(99, 5),
            u(K::Unspecified as i32, 6),
        ]);
        assert_eq!(
            got,
            [
                ("pet".to_string(), 2),
                ("shop_product".to_string(), 5),
                ("unknown_98".to_string(), 3),
                ("unknown_99".to_string(), 5),
                ("unknown_0".to_string(), 6),
            ]
            .into()
        );
    }

    #[test]
    fn rarities_are_each_their_own_on_items_and_socketables() {
        use v1::Rarity as R;
        for (r, want) in [
            (R::Unspecified, Rarity::Unknown),
            (R::Common, Rarity::Common),
            (R::Uncommon, Rarity::Uncommon),
            (R::Rare, Rarity::Rare),
            (R::Elite, Rarity::Elite),
            (R::Epic, Rarity::Epic),
            (R::Legendary, Rarity::Legendary),
            (R::Mythic, Rarity::Mythic),
            (R::Unique, Rarity::Unique),
        ] {
            assert_eq!(Rarity::from(r), want, "{r:?}");
            let label = v1::ItemLabel {
                rarity: r as i32,
                ..Default::default()
            };
            assert_eq!(ItemLabel::from(&label).rarity, want);
            let gem = v1::Socketable {
                rarity: r as i32,
                ..Default::default()
            };
            assert_eq!(Socketable::from(&gem).rarity, want);
        }
    }

    #[test]
    fn only_the_icons_not_given_last_time_are_asked_for_again() {
        use v1::IconKind::{Item, Skill};
        let names = [(Skill, "a"), (Item, "a"), (Item, "b")];
        let missed = vec![
            (Item as i32, "a".to_string()),
            (Skill as i32, "z".to_string()),
        ];
        assert_eq!(still_missing(&names, &missed), [(Item, "a")]);
        assert!(still_missing(&names, &[]).is_empty());
    }

    /// A core that gives each icon named in `given` as a PNG of its name, answers `odd` with something not an
    /// image and the rest with an error; what was asked for is kept, in order.
    struct Icons {
        given: Vec<&'static str>,
        asked: Mutex<Vec<String>>,
    }

    impl Requests for Icons {
        fn call(&self, k: request::Kind) -> Result<response::Kind, String> {
            let request::Kind::GetIcon(g) = k else {
                return Err("not an icon".into());
            };
            self.asked.lock().push(g.name.clone());
            if self.given.contains(&g.name.as_str()) {
                Ok(response::Kind::Png(v1::Png {
                    data: g.name.into_bytes(),
                    dye_unknown: false,
                }))
            } else if g.name == "odd" {
                Ok(response::Kind::Ack(Default::default()))
            } else {
                Err("no such icon".into())
            }
        }
    }

    fn icons(given: &[&'static str]) -> Icons {
        Icons {
            given: given.to_vec(),
            asked: Mutex::default(),
        }
    }

    fn skills(version: &str, names: &[&str]) -> v1::GameData {
        v1::GameData {
            icons_version: version.into(),
            skill_icons: names
                .iter()
                .enumerate()
                .map(|(i, n)| (i as u32, n.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    fn asked(c: &Icons) -> Vec<String> {
        let mut v = std::mem::take(&mut *c.asked.lock());
        v.sort();
        v
    }

    /// Those given are kept; those not (an error, or not an image) are asked for again at the next start, and only
    /// they while the stamp is current.
    #[test]
    fn icons_not_given_are_asked_for_again_and_only_they() {
        let tmp = tempfile::tempdir().unwrap();
        let game = skills("v1", &["a", "b", "odd"]);
        let core = icons(&["a"]);
        assert_eq!(icons_from(&core, &game, tmp.path()), Ok(1));
        assert_eq!(asked(&core), ["a", "b", "odd"]);
        let dir = icon_dir(tmp.path());
        assert_eq!(std::fs::read(dir.join("skill/a.png")).unwrap(), b"a");
        assert!(!dir.join("skill/b.png").exists());
        let names = [
            (v1::IconKind::Skill, "a"),
            (v1::IconKind::Skill, "b"),
            (v1::IconKind::Skill, "odd"),
        ];
        assert_eq!(
            std::fs::read_to_string(dir.join("stamp")).unwrap(),
            icons_stamp("v1", &names)
        );
        // Next start: only the two missed; b given now, odd still not.
        let core = icons(&["b"]);
        assert_eq!(icons_from(&core, &game, tmp.path()), Ok(1));
        assert_eq!(asked(&core), ["b", "odd"]);
        // And then only odd.
        let core = icons(&[]);
        assert_eq!(icons_from(&core, &game, tmp.path()), Ok(0));
        assert_eq!(asked(&core), ["odd"]);
    }

    /// The stamp is current only when it says the same: another version, other names (also as many), or a stamp of
    /// an older form, and every icon is asked for again; so too when the list of those missed is gone.
    #[test]
    fn icons_are_all_asked_for_again_unless_the_stamp_says_the_same() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = icon_dir(tmp.path());
        let all = ["a", "b"];
        let game = skills("v1", &all);
        assert_eq!(icons_from(&icons(&all), &game, tmp.path()), Ok(2));
        let again = |game: &v1::GameData| {
            let core = icons(&all);
            icons_from(&core, game, tmp.path()).unwrap();
            asked(&core)
        };
        assert!(again(&game).is_empty());
        assert_eq!(again(&skills("v2", &all)), all);
        // As many names, others: c in place of b.
        assert_eq!(again(&skills("v2", &["a", "c"])), ["a", "c"]);
        assert_eq!(again(&skills("v2", &all)), all);
        // A stamp an older build wrote (the version, how many, `dye`).
        std::fs::write(dir.join("stamp"), "v2:2:dye").unwrap();
        assert_eq!(again(&skills("v2", &all)), all);
        // Current, but which were missed is not known.
        std::fs::remove_file(dir.join(MISSED)).unwrap();
        assert_eq!(again(&skills("v2", &all)), all);
        assert!(again(&skills("v2", &all)).is_empty());
    }

    /// The stamp is written last: a run that stops partway (here: an icon that cannot be written) leaves none, so
    /// all are asked for again.
    #[test]
    fn a_run_that_stops_partway_leaves_no_stamp() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = icon_dir(tmp.path());
        std::fs::create_dir_all(&dir).unwrap();
        // A file where the skill icons' folder goes.
        std::fs::write(dir.join("skill"), b"").unwrap();
        let game = skills("v1", &["a"]);
        assert!(icons_from(&icons(&["a"]), &game, tmp.path()).is_err());
        assert!(!dir.join("stamp").exists());
    }

    #[test]
    fn the_dye_unknown_list_is_empty_only_when_it_was_never_written() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("dye-unknown.json");
        assert_eq!(read_dye_unknown(&path), Ok(Vec::new()));
        std::fs::write(&path, br#"["a","b"]"#).unwrap();
        assert_eq!(
            read_dye_unknown(&path),
            Ok(vec!["a".to_string(), "b".to_string()])
        );
        std::fs::write(&path, b"not json").unwrap();
        assert!(read_dye_unknown(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(
            read_dye_unknown(&path).is_err(),
            "a folder in its place is a read error, not an empty list"
        );
    }

    #[test]
    fn the_cache_holds_while_the_version_does() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let mut g = v1::GameData::default();
        g.jobs.insert(3, "法師".into());
        g.named_effects.push(9);
        let mut b = b"11-1-2\n".to_vec();
        g.encode(&mut b).unwrap();
        crate::fs::write_atomic(&dir.join(FILE), &b).unwrap();
        assert_eq!(cached(&dir.join(FILE), "11-1-2"), Some(g));
        assert_eq!(cached(&dir.join(FILE), "12-1-2"), None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }
}
