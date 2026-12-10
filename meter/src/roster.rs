//! Who is who in a zone, as the core tells it (`Actor` events).

use mmk_proto::v1::{self, ActorKind};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Who is who in the zone we are in. Entity ids are given per zone, so this starts over in each one.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Roster {
    /// Player names by entity id.
    pub names: HashMap<u64, String>,
    /// Our own character's id.
    pub self_ids: HashSet<u64>,
    /// Monster key by entity id.
    pub npc_kinds: HashMap<u64, u32>,
    /// Companion key by entity id (NPCs fighting with us).
    pub companions: HashMap<u64, u32>,
    /// Pets: (owner id, pet key) by entity id.
    pub pets: HashMap<u64, (u64, u32)>,
    /// Job key by player id.
    pub jobs: HashMap<u64, u32>,
    /// Attack power by player id, as told when they came into view.
    pub attack: HashMap<u64, u64>,
    /// Defence power by monster id, as told when they came into view.
    pub defence: HashMap<u64, u64>,
    /// Monsters whose hit points the game hides from us: hits by others on them are not known.
    pub hp_hidden: HashSet<u64>,
    /// Enhancement grade of our own skills, by skill key. Kept across zones (they are the character's).
    pub grades: BTreeMap<u32, u32>,
}

impl Roster {
    /// `id` is our own character, or a pet of it.
    pub fn is_ours(&self, id: u64) -> bool {
        self.self_ids.contains(&id)
            || self
                .pets
                .get(&id)
                .is_some_and(|(owner, _)| self.self_ids.contains(owner))
    }

    /// What the core now knows about an entity: all it knows, so what it leaves out is not known.
    pub(crate) fn learn(&mut self, a: &v1::Actor) {
        if a.kind == ActorKind::Self_ as i32 {
            self.self_ids.insert(a.id);
        } else {
            // A pet first taken for our character.
            self.self_ids.remove(&a.id);
        }
        if let Some(n) = &a.name {
            self.names.insert(a.id, n.clone());
        }
        if let Some(j) = a.job {
            self.jobs.insert(a.id, j);
        }
        if let Some(k) = a.npc {
            self.npc_kinds.insert(a.id, k);
        }
        if let Some(k) = a.companion {
            self.companions.insert(a.id, k);
        }
        if let (Some(k), Some(owner)) = (a.pet, a.owner) {
            self.pets.insert(a.id, (owner, k));
        }
        if let Some(v) = a.attack {
            self.attack.insert(a.id, v);
        }
        if let Some(v) = a.defence {
            self.defence.insert(a.id, v);
        }
        if a.hp_hidden == Some(true) {
            self.hp_hidden.insert(a.id);
        }
    }

    /// Everything known about entity `id`, as `learn` takes it.
    pub(crate) fn actor(&self, t: f64, id: u64) -> v1::Actor {
        let pet = self.pets.get(&id);
        let kind = if self.self_ids.contains(&id) {
            ActorKind::Self_
        } else if pet.is_some() {
            ActorKind::Pet
        } else if self.companions.contains_key(&id) {
            ActorKind::Companion
        } else if self.npc_kinds.contains_key(&id) {
            ActorKind::Npc
        } else if self.names.contains_key(&id) {
            ActorKind::Player
        } else {
            ActorKind::Unspecified
        };
        v1::Actor {
            t,
            id,
            kind: kind as i32,
            name: self.names.get(&id).cloned(),
            job: self.jobs.get(&id).copied(),
            npc: self.npc_kinds.get(&id).copied(),
            companion: self.companions.get(&id).copied(),
            pet: pet.map(|p| p.1),
            owner: pet.map(|p| p.0),
            attack: self.attack.get(&id).copied(),
            defence: self.defence.get(&id).copied(),
            hp_hidden: self.hp_hidden.contains(&id).then_some(true),
        }
    }

    /// Entity `old` goes on as `new` (the core tells what `new` is right after): pets it owned are `new`'s.
    pub(crate) fn rename(&mut self, old: u64, new: u64) {
        for p in self.pets.values_mut() {
            if p.0 == old {
                p.0 = new;
            }
        }
    }
}
