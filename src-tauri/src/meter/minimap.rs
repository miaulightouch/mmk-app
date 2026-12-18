//! Live-only, source-local observations for the click-through overlay.
//! The main webview may have stopped rendering while minimized.
use mmk_proto::v1::{self, fact::Body};
use std::collections::{BTreeMap, VecDeque};

const AREAS: usize = 128;
const GATES: usize = 512;
const ALLIES: usize = 64;
type Point = [f32; 2];

#[derive(Default)]
pub(crate) struct Map {
    region: Option<i32>,
    owner: Option<(u64, Option<String>, Option<String>)>,
    here: Option<(u64, Point)>,
    party: BTreeMap<u64, Point>,
    zones: VecDeque<(u64, u64)>,
    places: VecDeque<(u64, Vec<Point>)>,
}

#[derive(serde::Serialize)]
pub(crate) struct Snapshot {
    here: [f32; 2],
    party: Vec<[f32; 2]>,
    gates: Vec<[f32; 2]>,
}

impl Map {
    fn area(&self, generation: u64) -> Option<u64> {
        self.zones
            .iter()
            .rev()
            .find(|(g, _)| *g == generation)
            .map(|(_, id)| *id)
    }

    pub(super) fn observe(&mut self, f: &v1::Fact, region: i32) {
        if !matches!(f.region(), v1::Region::Tw | v1::Region::Jp)
            || (region != 0 && f.region != region)
            || self.region.is_some_and(|r| r != f.region)
        {
            return;
        }
        self.region = Some(f.region);
        match f.body.as_ref() {
            Some(Body::Zone(z)) if z.zone_generation != 0 => {
                self.zones.retain(|(g, _)| *g != z.zone_generation);
                if let Some(id) = z.zone_id.filter(|id| *id != 0) {
                    self.zones.push_back((z.zone_generation, id));
                    if self.zones.len() > AREAS {
                        self.zones.pop_front();
                    }
                }
            }
            Some(Body::MapSighting(s))
                if s.kind() == v1::map_sighting::Kind::MoonGate
                    && s.sheet_id != 0
                    && s.x.is_finite()
                    && s.y.is_finite() =>
            {
                let Some(area) = self.area(s.zone_generation) else {
                    return;
                };
                let point = [s.x, s.y];
                if let Some((_, gates)) = self.places.iter_mut().find(|(id, _)| *id == area) {
                    if gates.len() < GATES && !gates.contains(&point) {
                        gates.push(point);
                    }
                } else {
                    self.places.push_back((area, vec![point]));
                    if self.places.len() > AREAS {
                        self.places.pop_front();
                    }
                }
            }
            Some(Body::Entity(e)) if e.instance_id != 0 => {
                self.party.remove(&e.instance_id);
                let next = if e.action() == v1::EntityAction::Upsert
                    && e.kind() == v1::EntityKind::Player
                    && e.is_local == Some(true)
                {
                    Some((e.instance_id, e.character_id.clone(), f.account_id.clone()))
                } else if self.owner.as_ref().is_some_and(|o| o.0 == e.instance_id) {
                    None
                } else {
                    return;
                };
                if f.source_zone.is_some()
                    && let (Some(old), Some(new)) = (&mut self.owner, &next)
                    && old.0 == new.0
                    && old.1 == new.1
                    && old.2.is_none()
                    && new.2.is_some()
                {
                    old.2 = new.2.clone();
                }
                if self.owner != next {
                    self.owner = next;
                    self.here = None;
                    self.party.clear();
                }
            }
            Some(Body::CharacterPosition(p)) => {
                let Some(owner) = &self.owner else { return };
                let point = [p.x, p.y];
                let zone = p
                    .zone_generation
                    .filter(|g| *g != 0 && p.x.is_finite() && p.y.is_finite());
                if p.instance_id == owner.0 {
                    if self.here.map(|(g, _)| g) != zone {
                        self.party.clear();
                    }
                    self.here = zone.map(|g| (g, point));
                } else if p.instance_id != 0
                    && p.is_teammate == Some(true)
                    && self.here.is_some_and(|(g, _)| Some(g) == zone)
                    && (self.party.len() < ALLIES || self.party.contains_key(&p.instance_id))
                {
                    self.party.insert(p.instance_id, point);
                } else {
                    self.party.remove(&p.instance_id);
                }
            }
            // Positions carry the core's current confirmation. After a roster
            // change wait for fresh evidence, without retaining player names.
            Some(Body::PartyRoster(r))
                if self.here.is_some_and(|(g, _)| g == r.zone_generation) =>
            {
                self.party.clear()
            }
            _ => {}
        }
    }

    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let (generation, here) = self.here?;
        let gates = self
            .area(generation)
            .and_then(|area| self.places.iter().find(|(id, _)| *id == area))
            .map(|(_, gates)| gates.clone())
            .unwrap_or_default();
        Some(Snapshot {
            here,
            party: self.party.values().copied().collect(),
            gates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Meter;
    use mmk_proto::v1::{self, configure::Source, event::Body as Event, fact::Body};

    fn emit(m: &mut Meter, event: Event) {
        m.observe(1, &v1::Event { body: Some(event) });
    }
    fn send(m: &mut Meter, source: u64, body: Body) {
        emit(
            m,
            Event::Facts(v1::FactBatch {
                facts: vec![v1::Fact {
                    source_generation: source,
                    region: v1::Region::Tw as i32,
                    body: Some(body),
                    ..Default::default()
                }],
            }),
        );
    }
    fn position(instance_id: u64, zone: u64, team: bool) -> Body {
        Body::CharacterPosition(v1::CharacterPosition {
            instance_id,
            zone_generation: Some(zone),
            x: 1.,
            y: -2.,
            is_teammate: team.then_some(true),
        })
    }
    fn zone(zone_generation: u64, area: u64) -> Body {
        Body::Zone(v1::Zone {
            zone_generation,
            zone_id: Some(area),
            field_channel: false,
        })
    }
    fn gate() -> Body {
        Body::MapSighting(v1::MapSighting {
            zone_generation: 1,
            sheet_id: 42,
            kind: v1::map_sighting::Kind::MoonGate as i32,
            x: 2.,
            y: 8.,
        })
    }
    fn owner(instance_id: u64) -> Body {
        Body::Entity(v1::Entity {
            instance_id,
            character_id: Some("local".into()),
            is_local: Some(true),
            action: v1::EntityAction::Upsert as i32,
            kind: v1::EntityKind::Player as i32,
            ..Default::default()
        })
    }
    fn start(m: &mut Meter, n: u64) {
        emit(
            m,
            Event::SourceStarted(v1::SourceStarted {
                live_capture: None,
                source_generation: n,
            }),
        );
    }
    fn seed(live: bool) -> Meter {
        let mut m = Meter::default();
        m.configured(
            1,
            &v1::Configure {
                client: Some(v1::Client {
                    region: v1::Region::Tw as i32,
                    ..Default::default()
                }),
                source: Some(if live {
                    Source::Live(Default::default())
                } else {
                    Source::Recording(Default::default())
                }),
                ..Default::default()
            },
        );
        start(&mut m, 1);
        send(&mut m, 1, zone(1, 10));
        send(&mut m, 1, gate());
        send(&mut m, 1, owner(1));
        send(&mut m, 1, position(1, 1, false));
        m
    }
    #[test]
    fn late_confirmation_preserves_position() {
        let mut m = seed(true);
        emit(
            &mut m,
            Event::Facts(v1::FactBatch {
                facts: vec![v1::Fact {
                    source_generation: 1,
                    source_zone: Some(1),
                    region: v1::Region::Tw as i32,
                    account_id: Some("synthetic".into()),
                    body: Some(owner(1)),
                    ..Default::default()
                }],
            }),
        );
        assert!(m.minimap.snapshot().is_some());
    }
    #[test]
    fn remembers_gates_by_area_and_only_displays_confirmed_party_in_this_visit() {
        let mut m = seed(true);
        send(&mut m, 1, gate());
        send(&mut m, 1, position(2, 1, false));
        send(&mut m, 1, position(3, 2, true));
        let map = m.minimap.snapshot().expect("live location");
        assert_eq!(map.here, [1., -2.]);
        assert_eq!(map.gates, [[2., 8.]]);
        assert!(map.party.is_empty());
        send(&mut m, 1, position(4, 1, true));
        assert_eq!(m.minimap.snapshot().unwrap().party, [[1., -2.]]);
        send(
            &mut m,
            1,
            Body::PartyRoster(v1::PartyRoster {
                zone_generation: 1,
                local_character_id: "local".into(),
                change: Some(v1::party_roster::Change::Removed("other".into())),
            }),
        );
        assert!(m.minimap.snapshot().unwrap().party.is_empty());
        send(&mut m, 1, zone(2, 11));
        send(&mut m, 1, position(1, 2, false));
        assert!(m.minimap.snapshot().unwrap().gates.is_empty());
        send(&mut m, 1, zone(3, 10));
        send(&mut m, 1, position(1, 3, false));
        assert_eq!(m.minimap.snapshot().unwrap().gates, [[2., 8.]]);
    }
    #[test]
    fn invalidates_on_owner_loss_and_source_change_and_never_maps_replay() {
        let mut m = seed(true);
        assert!(m.minimap.snapshot().is_some());
        send(&mut m, 1, owner(9));
        assert!(m.minimap.snapshot().is_none());
        send(&mut m, 1, position(9, 1, false));
        assert!(m.minimap.snapshot().is_some());
        m.lost(m.current().unwrap());
        assert!(m.minimap.snapshot().is_none());
        send(&mut m, 1, owner(9));
        send(&mut m, 1, zone(2, 10));
        send(&mut m, 1, position(9, 2, false));
        assert!(m.minimap.snapshot().unwrap().gates.is_empty());
        start(&mut m, 2);
        send(&mut m, 1, owner(9));
        send(&mut m, 1, position(9, 2, false));
        assert!(m.minimap.snapshot().is_none());
        assert!(seed(false).minimap.snapshot().is_none());
    }
}
