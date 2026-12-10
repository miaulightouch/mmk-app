//! Where we and our party are on the map, and the props near us (chests, quest orbs): what the minimap overlay draws
//! (src/overlay/MinimapApp.vue). Coordinates are on the zone's own plane, a new zone starts them over (units and north: see mmk.proto's top).
//! Other players and monsters are not told by the game, so only our party is here.
use mmk_proto::v1::{self, ActorKind, event::Kind};
use serde::Serialize;
use std::collections::HashMap;

/// Where one entity stands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    /// Radians clockwise from +y (0: +y, π/2: +x; +y as north is inferred); none: not told.
    pub heading: Option<f32>,
}

/// A party member in view.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Mate {
    pub name: String,
    pub at: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum PropKind {
    Chest,
    QuestOrb,
}

/// A prop of the map in view.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Prop {
    pub kind: PropKind,
    /// Its row key in the client's tables (`GameData.map_objects`).
    pub key: u32,
    pub x: f32,
    pub y: f32,
}

/// What the minimap shows (`minimap` event).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MapView {
    /// Where we are; none until the game tells (a few seconds into a zone).
    pub me: Option<Spot>,
    pub party: Vec<Mate>,
    pub props: Vec<Prop>,
}

#[derive(Debug, Default)]
pub struct Book {
    me: Option<Spot>,
    spots: HashMap<u64, Spot>,
    names: HashMap<u64, String>,
    members: Vec<u64>,
    props: HashMap<u64, Prop>,
}

impl Book {
    /// Take in an event; true if what the minimap shows changed.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        match e.kind.as_ref() {
            // A new zone, or the core forgot who is who (and where they are).
            Some(Kind::Zone(_) | Kind::CoreReset(_)) => {
                let had = self.me.is_some() || !self.props.is_empty() || !self.members.is_empty();
                *self = Self::default();
                had
            }
            Some(Kind::Actor(a)) if a.kind == ActorKind::Player as i32 => {
                match &a.name {
                    Some(n) if !n.is_empty() => {
                        self.names.insert(a.id, n.clone());
                    }
                    _ => {}
                }
                self.members.contains(&a.id)
            }
            Some(Kind::Positions(p)) => {
                let mut changed = false;
                for s in &p.positions {
                    let spot = Spot {
                        x: s.x,
                        y: s.y,
                        heading: s.heading,
                    };
                    if s.is_self {
                        changed |= self.me != Some(spot);
                        self.me = Some(spot);
                    } else {
                        changed |= self.spots.insert(s.id, spot) != Some(spot);
                    }
                }
                changed
            }
            Some(Kind::PartyRoster(m)) => {
                let now = if m.in_party {
                    m.members.clone()
                } else {
                    vec![]
                };
                let changed = self.members != now;
                self.members = now;
                // Whoever left the party takes the place with them (the core tells a place only when it changes,
                // so one that rejoins is not told again until it moves: the old one is not kept for it).
                let members = &self.members;
                self.spots.retain(|id, _| members.contains(id));
                changed
            }
            Some(Kind::MapObject(o)) => {
                let kind = match v1::MapObjectKind::try_from(o.kind) {
                    Ok(v1::MapObjectKind::Chest) => PropKind::Chest,
                    Ok(v1::MapObjectKind::QuestOrb) => PropKind::QuestOrb,
                    _ => return false,
                };
                let p = Prop {
                    kind,
                    key: o.key,
                    x: o.x,
                    y: o.y,
                };
                self.props.insert(o.id, p.clone()) != Some(p)
            }
            Some(Kind::MapObjectGone(o)) => self.props.remove(&o.id).is_some(),
            // A teammate out of view: where they are is not known, so no last place is drawn for them (they are still
            // in the party).
            Some(Kind::PositionGone(g)) => {
                self.spots.remove(&g.id).is_some() && self.members.contains(&g.id)
            }
            _ => false,
        }
    }

    pub fn view(&self) -> MapView {
        let mut party: Vec<Mate> = self
            .members
            .iter()
            .filter_map(|id| {
                Some(Mate {
                    name: self.names.get(id).cloned().unwrap_or_default(),
                    at: *self.spots.get(id)?,
                })
            })
            .collect();
        party.sort_by(|a, b| a.name.cmp(&b.name));
        let mut props: Vec<Prop> = self.props.values().cloned().collect();
        props.sort_by(|a, b| {
            (a.x, a.y)
                .partial_cmp(&(b.x, b.y))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        MapView {
            me: self.me,
            party,
            props,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(k: Kind) -> v1::Event {
        v1::Event { kind: Some(k) }
    }

    fn at(id: u64, is_self: bool, x: f32, y: f32) -> v1::EntityPosition {
        v1::EntityPosition {
            id,
            is_self,
            x,
            y,
            heading: Some(0.0),
        }
    }

    #[test]
    fn the_party_in_view_is_drawn_with_names_and_a_zone_starts_over() {
        let mut b = Book::default();
        b.event(&ev(Kind::Actor(v1::Actor {
            id: 7,
            kind: ActorKind::Player as i32,
            name: Some("友".into()),
            ..Default::default()
        })));
        assert!(b.event(&ev(Kind::PartyRoster(v1::PartyRoster {
            t: 0.0,
            in_party: true,
            members: vec![7, 8],
        }))));
        // 8 is in the party but not seen yet: not drawn.
        assert!(b.event(&ev(Kind::Positions(v1::Positions {
            t: 1.0,
            positions: vec![
                at(0, true, 1.0, 2.0),
                at(7, false, 5.0, -3.0),
                at(9, false, 1.0, 1.0)
            ],
        }))));
        let v = b.view();
        assert_eq!(v.me.map(|m| (m.x, m.y)), Some((1.0, 2.0)));
        assert_eq!(v.party.len(), 1);
        assert_eq!(v.party[0].name, "友");
        // The same again changes nothing.
        assert!(!b.event(&ev(Kind::Positions(v1::Positions {
            t: 1.1,
            positions: vec![at(7, false, 5.0, -3.0)],
        }))));
        // Out of view: no last place drawn, still in the party; seen again, drawn again.
        assert!(b.event(&ev(Kind::PositionGone(v1::PositionGone { t: 1.2, id: 7 }))));
        assert!(b.view().party.is_empty());
        assert!(!b.event(&ev(Kind::PositionGone(v1::PositionGone { t: 1.25, id: 7 }))));
        assert!(b.event(&ev(Kind::Positions(v1::Positions {
            t: 1.3,
            positions: vec![at(7, false, 6.0, -3.0)],
        }))));
        assert_eq!(b.view().party.len(), 1);
        // Leaving the party takes the place away, and coming back does not bring the old one.
        assert!(b.event(&ev(Kind::PartyRoster(v1::PartyRoster {
            t: 1.5,
            in_party: false,
            members: vec![],
        }))));
        assert!(b.view().party.is_empty());
        b.event(&ev(Kind::PartyRoster(v1::PartyRoster {
            t: 1.6,
            in_party: true,
            members: vec![7],
        })));
        assert!(b.view().party.is_empty());
        assert!(b.event(&ev(Kind::Zone(v1::Zone { t: 2.0, zone: 3 }))));
        assert_eq!(b.view(), MapView::default());
    }

    #[test]
    fn a_core_reset_forgets_what_the_minimap_shows() {
        let mut b = Book::default();
        assert!(b.event(&ev(Kind::MapObject(v1::MapObject {
            t: 0.0,
            id: 1,
            kind: v1::MapObjectKind::Chest as i32,
            key: 4,
            x: 1.0,
            y: 2.0,
            rotation: None,
        }))));
        assert!(b.event(&ev(Kind::CoreReset(v1::CoreReset {
            t: 1.0,
            error: "x".into(),
        }))));
        assert_eq!(b.view(), MapView::default());
        assert!(!b.event(&ev(Kind::CoreReset(v1::CoreReset::default()))));
    }

    #[test]
    fn props_come_and_go_and_only_chests_and_orbs_are_kept() {
        let mut b = Book::default();
        let prop = |id, kind: v1::MapObjectKind| {
            ev(Kind::MapObject(v1::MapObject {
                t: 0.0,
                id,
                kind: kind as i32,
                key: 4,
                x: 1.0,
                y: 2.0,
                rotation: None,
            }))
        };
        assert!(b.event(&prop(1, v1::MapObjectKind::Chest)));
        assert!(b.event(&prop(2, v1::MapObjectKind::QuestOrb)));
        assert!(!b.event(&prop(3, v1::MapObjectKind::Unspecified)));
        assert_eq!(b.view().props.len(), 2);
        assert!(b.event(&ev(Kind::MapObjectGone(v1::MapObjectGone {
            t: 0.0,
            id: 1
        }))));
        assert_eq!(b.view().props.len(), 1);
    }
}
