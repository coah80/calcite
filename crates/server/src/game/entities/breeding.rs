use calcite_data::entity_type_id;
use calcite_protocol::play;

use super::mob::{self, Breeding, Brood};
use super::{Behavior, awarded, create_entity, unstick_orb};
use crate::game::Game;
use crate::game::sounds::NEUTRAL;

const LOVE_EVENT: u8 = 18;
const PARENT_AGE: i32 = 6000;
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const LOOT_CHANCE: f32 = 0.55;

impl Game {
    pub(super) fn hatch_offspring(&mut self, level: usize, parent: i32, offspring: &mob::EggOffspring) {
        let Some(mother) = self.entities[level].get(parent) else {
            return;
        };
        let position = mother.body.position;
        let Some(mut child) = create_entity(mother.kind, self.shared.next_entity_id()) else {
            return;
        };
        let biome = self.shared.world.biome(level, mother.body.block_position());
        match offspring.baby {
            mob::EggBaby::Animal(inherit, sound) => {
                mob::pass_on(&mut child, (mother, mother), (inherit, sound), &mut self.shared.world.levels[level].random, biome);
                mob::make_baby(&mut child);
            }
            mob::EggBaby::Villager { from_biome } => {
                let kind = if from_biome { mob::villager_type_of_biome(biome) } else { mob::villager_type(mother) };
                let age = mob::baby_start_age(child.kind);
                mob::bear_villager(&mut child, kind, age);
            }
            mob::EggBaby::Zombie { .. } | mob::EggBaby::Plain => mob::make_baby(&mut child),
        }
        child.snap_to(position);
        child.body.rotation = [0.0; 2];
        child.apply_components(&offspring.stack);
        let child_id = child.id;
        if !self.spawn_with_reason(level, child, "SPAWNER_EGG") { return; }
        let Some(child) = self.entities[level].get_mut(child_id) else {
            return;
        };
        mob::trust_fox(child, offspring.spawner);
        if let mob::EggBaby::Zombie { loot_roll } = offspring.baby {
            let special = calcite_world::special_multiplier(self.shared.world.effective_difficulty(level, child.body.block_position()));
            if let Behavior::Mob(zombie) = &mut child.behavior {
                zombie.can_pick_up_loot = loot_roll < LOOT_CHANCE * special;
            }
        }
    }

    fn love_causes(&self, breeding: &Breeding, partner_cause: Option<u128>) -> [Option<u128>; 2] {
        let online = |cause: &u128| self.player_by_profile(*cause).is_some();
        [breeding.love_cause.filter(online), partner_cause.filter(online)]
    }

    fn breed_without_offspring(&mut self, level: usize, (parent, position): (i32, [f64; 3]), breeding: &Breeding, causes: [Option<u128>; 2]) {
        if let Some(cause) = causes[0].or(causes[1]) {
            self.award_animal_bred(cause, (level, [parent, breeding.partner]), None);
        }
        self.age_partner(level, breeding.partner);
        if matches!(breeding.brood, Brood::Frogspawn | Brood::SnifferEgg { .. }) {
            self.send_to_entity_trackers(level, parent, &play::entity_event(parent, LOVE_EVENT));
        }
        self.spawn_breeding_experience(level, position, breeding.experience);
        if let Brood::SnifferEgg { at, plop } = breeding.brood {
            if let Some(plop) = plop {
                self.play_footstep(level, &plop, NEUTRAL, None);
            }
            self.spawn_at_location(level, mob::sniffer_egg(), at);
        }
    }

    fn age_partner(&mut self, level: usize, partner: i32) {
        if let Some(Behavior::Mob(partner)) = self.entities[level].get_mut(partner).map(|entity| &mut entity.behavior)
            && let Some(animal) = partner.kind.animal_mut()
        {
            animal.ageable.age = PARENT_AGE;
            animal.in_love = 0;
        }
    }

    fn spawn_breeding_experience(&mut self, level: usize, position: [f64; 3], experience: Option<i32>) {
        if let Some(value) = experience {
            let kind = entity_type_id(EXPERIENCE_ORB).expect("vanilla has experience orbs");
            let mut orb = awarded(self.shared.next_entity_id(), kind, position, [0.0; 3], value);
            unstick_orb(&mut orb, &self.shared.world.levels[level], &self.entities[level]);
            self.spawn_entity(level, orb);
        }
    }

    pub(super) fn breed(&mut self, level: usize, parent: i32, breeding: &Breeding) {
        let store = &self.entities[level];
        let (Some(mother), Some(father)) = (store.get(parent), store.get(breeding.partner)) else {
            return;
        };
        let position = mother.body.position;
        let partner_cause = mob::state(father).and_then(|mob| mob.kind.animal()).and_then(|animal| animal.love_cause);
        let causes = self.love_causes(breeding, partner_cause);
        if !matches!(breeding.brood, Brood::Child) {
            return self.breed_without_offspring(level, (parent, position), breeding, causes);
        }
        let kind = breeding.inherit.child_type().unwrap_or(mother.kind);
        let Some(mut child) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        if let Behavior::Mob(baby) = &mut child.behavior
            && let Some(animal) = baby.kind.animal_mut()
        {
            animal.ageable.set_age(&mut child.data, mob::baby_start_age(child.kind));
        }
        let biome = self.shared.world.biome(level, position.map(|axis| axis.floor() as i32));
        mob::pass_on(&mut child, (mother, father), (breeding.inherit, breeding.sound), &mut self.shared.world.levels[level].random, biome);
        child.body.position = position;
        child.body.rotation = [0.0; 2];
        let fox = mob::is_fox(&child);
        if fox {
            for (index, cause) in causes.into_iter().enumerate() {
                if let Some(cause) = cause.filter(|cause| index == 0 || causes[0] != Some(*cause)) {
                    mob::trust_fox(&mut child, cause);
                }
            }
        }
        let cause = causes[0].or(causes[1]);
        let child_id = child.id;
        let (fresh, experience) = if self.shared.world.levels[level].plugin_events.smp.breed {
            let Some(xp) = self.review_birth(level, [parent, breeding.partner], child, cause, breeding.experience) else { return };
            self.age_partner(level, parent);
            (None, xp)
        } else { (Some(child), breeding.experience) };
        if let Some(cause) = cause {
            let Some(child) = fresh.as_ref().or_else(|| self.entities[level].get(child_id)) else { return };
            let young = crate::game::commands::View::Entity(level, child).loot_facts(&self.shared);
            self.award_animal_bred(cause, (level, [parent, breeding.partner]), Some(&young));
        }
        self.age_partner(level, breeding.partner);
        for id in [parent, breeding.partner] {
            if let Some(entity) = self.entities[level].get_mut(id) {
                mob::spend_panda_gene_pick(entity);
            }
        }
        if !fox { self.send_to_entity_trackers(level, parent, &play::entity_event(parent, LOVE_EVENT)); }
        if let Some(child) = fresh {
            if !self.spawn_with_reason(level, child, "BREEDING") { return; }
        } else if !self.admit_birth(level, child_id) { return; }
        if fox { self.send_to_entity_trackers(level, parent, &play::entity_event(parent, LOVE_EVENT)); }
        self.spawn_breeding_experience(level, position, experience);
    }

    pub(super) fn villager_birth(&mut self, level: usize, parent: i32, birth: &mob::VillagerBirth) {
        const PARENT_AGE: i32 = 6000;
        const CHILD_AGE: i32 = -24000;
        const HAPPY_EVENT: u8 = 12;
        let Some(position) = self.entities[level].get(parent).map(|entity| entity.body.position) else {
            return;
        };
        if self.entities[level].get(birth.partner).is_none() {
            return;
        }
        let kind = calcite_data::entity_type_id(mob::VILLAGER).expect("vanilla registers the villager");
        let Some(mut child) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        mob::bear_villager(&mut child, birth.kind, CHILD_AGE);
        child.body.position = position;
        child.body.rotation = [0.0; 2];
        let dimension = self.shared.world.levels[level].name.clone();
        mob::remember_home(&mut child, dimension, birth.bed);
        let child_id = child.id;
        let fresh = if self.shared.world.levels[level].plugin_events.smp.breed {
            if self.review_birth(level, [parent, birth.partner], child, None, None).is_none() {
                self.shared.world.levels[level].poi.borrow_mut().release(birth.bed);
                return;
            }
            None
        } else { Some(child) };
        for adult in [parent, birth.partner] {
            if let Some(entity) = self.entities[level].get_mut(adult) {
                mob::set_villager_age(entity, PARENT_AGE);
            }
        }
        if let Some(child) = fresh { self.spawn_entity(level, child); } else if !self.admit_birth(level, child_id) { return; }
        self.send_to_entity_trackers(level, child_id, &play::entity_event(child_id, HAPPY_EVENT));
    }
}
