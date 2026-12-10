//! Our character as it is now, for the character page: who (name, job, level, combat score), where, how much it carries
//! and what it wears. Made from the core's facts as they come; not kept between runs.

use crate::game::GearEffect;
use mmk_proto::v1::{self, ActorKind, event::Kind};
use serde::Serialize;

/// Where a piece of equipment is worn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum EquipSlot {
    #[default]
    Other,
    Weapon,
    Head,
    Top,
    Bottom,
    Gloves,
    Shoes,
    Ring1,
    Ring2,
    Necklace,
    Emblem,
}

impl From<v1::EquipSlot> for EquipSlot {
    fn from(s: v1::EquipSlot) -> Self {
        use v1::EquipSlot as S;
        match s {
            S::Weapon => Self::Weapon,
            S::Head => Self::Head,
            S::Top => Self::Top,
            S::Bottom => Self::Bottom,
            S::Gloves => Self::Gloves,
            S::Shoes => Self::Shoes,
            S::Ring1 => Self::Ring1,
            S::Ring2 => Self::Ring2,
            S::Necklace => Self::Necklace,
            S::Emblem => Self::Emblem,
            S::Unspecified | S::Other => Self::Other,
        }
    }
}

/// How much is carried, and how much can be (either not known yet: None).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Load {
    pub weight: Option<f32>,
    pub capacity: Option<f32>,
}

impl From<&v1::Load> for Load {
    fn from(l: &v1::Load) -> Self {
        Self {
            weight: l.weight,
            capacity: l.capacity,
        }
    }
}

/// A piece of equipment worn.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Gear {
    pub slot: EquipSlot,
    /// Its key (`GameNames.equipment`).
    pub key: u32,
    /// Enhanced to +N.
    pub enhance: u32,
    /// Its combat attribute, and before what raises it.
    #[cfg_attr(test, ts(type = "number"))]
    pub attribute: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub base_attribute: i64,
    pub durability: Option<u32>,
    pub rune: bool,
    /// Sockets it has, and how many hold something.
    pub sockets: u32,
    pub socketed: u32,
    pub amplify: u32,
    #[cfg_attr(test, ts(type = "number"))]
    pub slot_bonus: i64,
    pub enchanted: bool,
    /// Its dye, as the end of its icon's name (`<icon>.<dye>`: the icon as dyed so); '': not dyed, or not told.
    pub dye: String,
    /// What each socket holds, in order (`GameNames.socketables` key; 0: empty).
    pub socket_keys: Vec<u32>,
    /// The rune carved into it (`GameNames.socketables` key; 0: none), and what it gives as enhanced.
    pub rune_key: u32,
    pub rune_effects: Vec<GearEffect>,
    /// What its enchantment and amplification give.
    pub enchant_effects: Vec<GearEffect>,
    /// What each socket gives (one list for each of `socket_keys`): the gem's own effects and its own rolls.
    pub socket_effects: Vec<Vec<GearEffect>>,
    /// What raising its rune further takes (missing: no rune, or no table for it).
    pub rune_enhance: Option<RuneEnhance>,
}

/// Where a carved rune's enhancement stands and what the steps after it take.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RuneEnhance {
    /// The enhancement points collected.
    #[cfg_attr(test, ts(type = "number"))]
    pub points: i64,
    /// The steps still to go, in order.
    pub steps: Vec<RuneEnhanceStep>,
    /// The points its current "+N" began at.
    #[cfg_attr(test, ts(type = "number"))]
    pub base: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RuneEnhanceStep {
    /// The "+N" it raises the rune to.
    pub step: u32,
    /// The chance it succeeds (0 to 1).
    pub success: f64,
    /// The points the rune has to have collected for this step.
    #[cfg_attr(test, ts(type = "number"))]
    pub points: i64,
    /// What one try costs.
    #[cfg_attr(test, ts(type = "number"))]
    pub gold: u64,
    pub materials: Vec<UpgradeMaterial>,
    /// What a try may also use (not part of its cost); missing: this step cannot use one.
    pub catalyst: Option<UpgradeMaterial>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct UpgradeMaterial {
    /// The item's key (`GameNames.items`).
    pub key: u32,
    pub amount: u32,
}

impl From<&v1::WornGear> for Gear {
    fn from(i: &v1::WornGear) -> Self {
        Self {
            slot: i.slot().into(),
            key: i.key,
            enhance: i.enhance,
            attribute: i.attribute,
            base_attribute: i.base_attribute,
            durability: i.durability,
            rune: i.rune,
            sockets: i.sockets,
            socketed: i.socketed,
            amplify: i.amplify,
            slot_bonus: i.slot_bonus,
            enchanted: i.enchanted,
            dye: dye_name(&i.dye),
            socket_keys: i.socket_keys.clone(),
            rune_key: i.rune_key,
            rune_effects: i.rune_effects.iter().map(GearEffect::from).collect(),
            enchant_effects: i.enchant_effects.iter().map(GearEffect::from).collect(),
            socket_effects: i
                .socket_effects
                .iter()
                .map(|s| s.effects.iter().map(GearEffect::from).collect())
                .collect(),
            rune_enhance: i.rune_enhance.as_ref().map(|r| RuneEnhance {
                points: r.points,
                base: r.base,
                steps: r
                    .steps
                    .iter()
                    .map(|x| RuneEnhanceStep {
                        step: x.step,
                        success: x.success,
                        points: x.points,
                        gold: x.gold,
                        materials: x
                            .materials
                            .iter()
                            .map(|m| UpgradeMaterial {
                                key: m.key,
                                amount: m.amount,
                            })
                            .collect(),
                        catalyst: x.catalyst.as_ref().map(|m| UpgradeMaterial {
                            key: m.key,
                            amount: m.amount,
                        }),
                    })
                    .collect(),
            }),
        }
    }
}

/// A dye as a name: `dye` and each channel's colour in hex; '' when none is dyed.
pub fn dye_name(dye: &[u32]) -> String {
    if dye.iter().all(|&c| c == 0) {
        return String::new();
    }
    std::iter::once("dye".to_string())
        .chain(dye.iter().map(|c| format!("{c:08x}")))
        .collect()
}

/// The dye a name made by [`dye_name`] tells.
pub fn dye_of(name: &str) -> Option<Vec<u32>> {
    let hex = name.strip_prefix("dye")?;
    (hex.len() % 8 == 0 && hex.len() <= 6 * 8 && !hex.is_empty())
        .then(|| {
            hex.as_bytes()
                .chunks(8)
                .map(|c| {
                    std::str::from_utf8(c)
                        .ok()
                        .and_then(|c| u32::from_str_radix(c, 16).ok())
                })
                .collect()
        })
        .flatten()
}

/// Our character now (`character` command, `character` web event).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Character {
    /// Its key (`SelfIdentity.character_id`, in decimal; `CharacterProgress.id`), once told.
    pub id: Option<String>,
    pub name: Option<String>,
    /// Job key (`GameNames.jobs`).
    pub job: Option<u32>,
    pub level: Option<u32>,
    pub combat_score: Option<u32>,
    /// Zone key (`GameNames.zones`; 0: in a zone not known).
    pub zone: Option<u32>,
    pub bag: Option<Load>,
    pub account_storage: Option<Load>,
    pub character_storage: Option<Load>,
    /// What it wears, once told (`equipment_known`): weapon first.
    pub equipment: Vec<Gear>,
    pub equipment_known: bool,
}

#[derive(Debug, Default)]
pub struct Book {
    pub now: Character,
    /// The fixed places the core saw (places.rs).
    pub places: crate::places::Places,
    /// Where we stand in the zone (metres), asked for apart from `now`: a walk must not re-send the character.
    pub at: Option<(f32, f32)>,
}

impl Book {
    /// Take in an event; true if what is shown changed.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        let before = self.now.clone();
        let c = &mut self.now;
        match e.kind.as_ref() {
            Some(Kind::Zone(z)) => {
                c.zone = Some(z.zone);
                // The plane starts over with the zone.
                self.at = None;
                self.places.visit();
            }
            Some(Kind::PlaceSeen(p)) => {
                // Kept, not shown: the character page does not change with it.
                if let Some(z) = c.zone {
                    self.places.seen(
                        &p.name,
                        crate::game::PlaceSpot {
                            zone: z,
                            x: p.x,
                            y: p.y,
                            gate: p.gate,
                        },
                    );
                }
                return false;
            }
            Some(Kind::Positions(p)) => {
                let Some(me) = p.positions.iter().rev().find(|e| e.is_self) else {
                    return false;
                };
                self.at = Some((me.x, me.y));
                return false;
            }
            Some(Kind::Actor(a)) if a.kind == ActorKind::Self_ as i32 => {
                if let Some(n) = &a.name {
                    self.rename(n);
                }
                if a.job.is_some() {
                    self.now.job = a.job;
                }
            }
            Some(Kind::SelfIdentity(i)) => {
                let id = i.character_id.to_string();
                if c.id.as_ref().is_some_and(|x| *x != id) {
                    // Another character: who it is is told anew.
                    (c.name, c.job, c.level, c.combat_score) = (None, None, None, None);
                }
                c.id = Some(id);
            }
            Some(Kind::SelfNamed(n)) => {
                self.rename(&n.name);
                if n.job.is_some() {
                    self.now.job = n.job;
                }
            }
            Some(Kind::Character(s)) => {
                c.bag = s.bag.as_ref().map(Load::from);
                c.account_storage = s.account_storage.as_ref().map(Load::from);
                c.character_storage = s.character_storage.as_ref().map(Load::from);
                c.equipment_known = s.equipment_known;
                c.equipment = s.equipment.iter().map(Gear::from).collect();
                c.equipment.sort_by_key(|g| g.slot as u8);
                if s.level.is_some() {
                    c.level = s.level;
                }
                if s.combat_score.is_some() {
                    c.combat_score = s.combat_score;
                }
            }
            _ => return false,
        }
        self.now != before
    }

    /// Another character: who it is is told anew. What it does, carries and wears may be told before its name
    /// on a new connection, and is told again whole for it: kept.
    fn rename(&mut self, name: &str) {
        let c = &mut self.now;
        if c.name.as_deref() != Some(name) {
            if c.name.is_some() {
                (c.job, c.level, c.combat_score) = (None, None, None);
            }
            c.name = Some(name.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dye_is_named_and_read_back() {
        assert_eq!(dye_name(&[]), "");
        assert_eq!(dye_name(&[0; 6]), "");
        let n = dye_name(&[0xff37_2128, 0, 0, 0, 0, 0]);
        assert_eq!(n, format!("dyeff372128{}", "0".repeat(40)));
        assert_eq!(dye_of(&n), Some(vec![0xff37_2128, 0, 0, 0, 0, 0]));
        assert_eq!(dye_of("dyexyz"), None);
        assert_eq!(dye_of("coloredicon"), None);
    }

    fn ev(k: Kind) -> v1::Event {
        v1::Event { kind: Some(k) }
    }

    #[test]
    fn a_moon_gate_seen_is_kept_as_one() {
        let mut b = Book::default();
        b.event(&ev(Kind::Zone(v1::Zone {
            zone: 7,
            ..Default::default()
        })));
        let seen = |name: &str, gate| {
            ev(Kind::PlaceSeen(v1::PlaceSeen {
                name: name.into(),
                x: 1.0,
                y: 2.0,
                gate,
                ..Default::default()
            }))
        };
        b.event(&seen("Gate", true));
        b.event(&seen("Giver", false));
        let m = b.places.merged(&Default::default());
        assert!(m["Gate"].gate && !m["Giver"].gate);
        assert_eq!(m["Gate"].zone, 7);
    }

    fn me(name: &str, job: u32) -> v1::Event {
        ev(Kind::Actor(v1::Actor {
            id: 5,
            kind: ActorKind::Self_ as i32,
            name: Some(name.into()),
            job: Some(job),
            ..Default::default()
        }))
    }

    fn state(level: Option<u32>) -> v1::Event {
        ev(Kind::Character(v1::CharacterState {
            t: 1.0,
            bag: Some(v1::Load {
                weight: Some(10.5),
                capacity: Some(1230.0),
            }),
            equipment: vec![
                v1::WornGear {
                    slot: v1::EquipSlot::Shoes as i32,
                    key: 2,
                    enhance: 3,
                    ..Default::default()
                },
                v1::WornGear {
                    slot: v1::EquipSlot::Weapon as i32,
                    key: 1,
                    enhance: 9,
                    rune: true,
                    ..Default::default()
                },
            ],
            equipment_known: true,
            level,
            combat_score: level.map(|_| 42367),
            ..Default::default()
        }))
    }

    fn identity(character_id: u64) -> v1::Event {
        ev(Kind::SelfIdentity(v1::SelfIdentity {
            t: 0.0,
            character_id,
            realm: 0,
        }))
    }

    #[test]
    fn its_key_is_told_and_another_key_is_another_character() {
        let mut b = Book::default();
        assert!(b.event(&identity(10)));
        assert!(b.event(&me("甲", 3)));
        assert!(!b.event(&identity(10)));
        assert_eq!(
            (b.now.id.as_deref(), b.now.name.as_deref()),
            (Some("10"), Some("甲"))
        );
        assert!(b.event(&identity(11)));
        assert_eq!(
            (b.now.id.as_deref(), b.now.name.as_deref(), b.now.job),
            (Some("11"), None, None)
        );
    }

    #[test]
    fn position_is_ours_on_a_grid_and_starts_over_with_a_zone() {
        let at = |x, y, is_self| {
            ev(Kind::Positions(v1::Positions {
                t: 0.0,
                positions: vec![v1::EntityPosition {
                    id: 1,
                    is_self,
                    x,
                    y,
                    heading: None,
                }],
            }))
        };
        let mut b = Book::default();
        assert!(!b.event(&at(12.0, 9.0, false)));
        // A walk does not change what is shown (the character is not sent again), only where we stand.
        assert!(!b.event(&at(12.4, -9.0, true)));
        assert_eq!(b.at, Some((12.4, -9.0)));
        assert!(b.event(&ev(Kind::Zone(v1::Zone { t: 0.0, zone: 7 }))));
        assert_eq!(b.at, None);
    }

    #[test]
    fn follows_our_character() {
        let mut b = Book::default();
        assert!(b.event(&ev(Kind::Zone(v1::Zone { t: 0.0, zone: 7 }))));
        assert!(b.event(&me("甲", 3)));
        assert!(b.event(&state(Some(85))));
        let c = &b.now;
        assert_eq!(
            (c.name.as_deref(), c.job, c.zone, c.level, c.combat_score),
            (Some("甲"), Some(3), Some(7), Some(85), Some(42367))
        );
        assert_eq!(
            c.bag,
            Some(Load {
                weight: Some(10.5),
                capacity: Some(1230.0)
            })
        );
        assert_eq!(
            c.equipment
                .iter()
                .map(|g| (g.slot, g.enhance))
                .collect::<Vec<_>>(),
            [(EquipSlot::Weapon, 9), (EquipSlot::Shoes, 3)]
        );
        // Told again unchanged: nothing to show.
        assert!(!b.event(&state(Some(85))));
        // Level not told this time: the one known stays.
        assert!(!b.event(&state(None)));
        assert_eq!(b.now.level, Some(85));
    }

    #[test]
    fn another_character_is_told_anew() {
        let mut b = Book::default();
        b.event(&ev(Kind::Zone(v1::Zone { t: 0.0, zone: 7 })));
        // What it wears may come before its name.
        b.event(&state(None));
        b.event(&me("甲", 3));
        assert_eq!(b.now.equipment.len(), 2);
        b.event(&state(Some(85)));
        assert!(b.event(&me("乙", 4)));
        let c = &b.now;
        assert_eq!(
            (c.name.as_deref(), c.job, c.zone, c.level, c.combat_score),
            (Some("乙"), Some(4), Some(7), None, None)
        );
    }
}
