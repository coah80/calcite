use calcite_data::damage_tags::{BYPASSES_ARMOR, BYPASSES_WOLF_ARMOR};
use calcite_data::game_rule_ids::SHOW_DEATH_MESSAGES;
use calcite_data::registry;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, Particles};
use calcite_protocol::write_varint;

use super::super::hurt::{Place, invulnerable_to};
use super::super::interact::held_is;
use super::super::wear::{wear_body, wear_body_by};
use super::super::{MobKind, MobState, mob_mut, state};
use super::Fauna;
use super::pet;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::{DeathNotice, Effect};
use crate::game::play::body::Footstep;
use crate::game::play::DamageSource;
use crate::game::sounds::{NEUTRAL, sound_id};

const WOLF_ARMOR: &str = "minecraft:wolf_armor";
const ARMADILLO_SCUTE: &str = "minecraft:armadillo_scute";
const ITEM_PARTICLE: &str = "minecraft:item";
const ITEM_REGISTRY: &str = "minecraft:item";
const CRACK_SOUND: &str = "minecraft:item.wolf_armor.crack";
const CRACK_LIFT: f64 = 1.0;
const CRACK_SPREAD: [f32; 3] = [0.2, 0.1, 0.2];
const CRACK_SPEED: f32 = 0.1;
const CRACK_COUNT: i32 = 20;
const CRACK_FRACTIONS: [f32; 3] = [0.32, 0.69, 0.95];
const TEMPLATE_COUNT: i32 = 1;
const NO_COMPONENTS: i32 = 0;

fn wolf(mob: &MobState) -> bool {
    matches!(mob.kind, MobKind::Fauna(Fauna::Wolf(_)))
}

pub fn hurt_server(entity: &mut Entity) {
    match &mut mob_mut(&mut entity.behavior).kind {
        MobKind::Fauna(Fauna::Wolf(wolf)) => wolf.pet.ordered_to_sit = false,
        MobKind::Fauna(Fauna::Parrot(parrot)) => parrot.pet.ordered_to_sit = false,
        MobKind::Fauna(Fauna::Bee(bee)) => bee.mind.pollinating = false,
        _ => {}
    }
}

pub fn armor_absorbs(mob: &MobState, source: &DamageSource) -> bool {
    wolf(mob) && mob.equipment.get(EquipmentSlot::Body).is_some_and(|armor| held_is(armor, WOLF_ARMOR)) && !source.is(BYPASSES_WOLF_ARMOR)
}

fn crackiness(damage: i32, max_damage: i32) -> usize {
    let fraction = (max_damage - damage) as f32 / max_damage as f32;
    CRACK_FRACTIONS.iter().position(|&limit| fraction < limit).unwrap_or(CRACK_FRACTIONS.len())
}

fn crackiness_of(stack: Option<&ItemStack>) -> usize {
    match stack.filter(|stack| stack.is_damageable()) {
        Some(stack) => crackiness(stack.damage_value(), stack.max_damage()),
        None => CRACK_FRACTIONS.len(),
    }
}

fn scute_particles(position: [f64; 3]) -> Effect {
    let particle = calcite_data::particle_id(ITEM_PARTICLE);
    let scute = registry(ITEM_REGISTRY).and_then(|items| items.id_of(ARMADILLO_SCUTE)).expect("vanilla has armadillo scutes");
    let mut bytes = Vec::new();
    for value in [particle, scute as i32, TEMPLATE_COUNT, NO_COMPONENTS, NO_COMPONENTS] {
        write_varint(&mut bytes, value);
    }
    let [x, y, z] = position;
    let at = [x, y + CRACK_LIFT, z];
    let packet = play::level_particles(&Particles { particle: &bytes, override_limiter: false, position: at, spread: CRACK_SPREAD, speed: [CRACK_SPEED; 3], randomization: 0, count: CRACK_COUNT, always_show: false });
    Effect::Nearby(packet, at)
}

pub fn actually_hurt(entity: &mut Entity, source: &DamageSource, damage: f32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    let Some(mob) = state(entity).filter(|mob| wolf(mob)) else {
        return false;
    };
    if !armor_absorbs(mob, source) {
        if !invulnerable_to(entity, source, place) && !source.is(BYPASSES_ARMOR) {
            wear_body(entity, source, damage, place, effects);
        }
        return false;
    }
    let before = mob.equipment.get(EquipmentSlot::Body).map_or((0, 0), |armor| (armor.damage_value(), armor.max_damage()));
    wear_body_by(entity, damage.ceil() as i32, place, effects);
    let after = crackiness_of(state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::Body)));
    if crackiness(before.0, before.1) != after {
        if !entity.data.boolean(SILENT) {
            let sound = Footstep { sound: sound_id(CRACK_SOUND).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
            effects.push(Effect::Sound(sound, NEUTRAL));
        }
        effects.push(scute_particles(entity.body.position));
    }
    true
}

pub fn died(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    let Some(mob) = state(entity) else {
        return;
    };
    if mob.kind.pet().is_none() {
        return;
    }
    if place.world.rules.boolean(SHOW_DEATH_MESSAGES)
        && let Some(owner) = pet::owner(&entity.data)
    {
        effects.push(Effect::DeathNotice(DeathNotice::Pet(owner)));
    }
    if let MobKind::Fauna(Fauna::Wolf(wolf)) = &mut mob_mut(&mut entity.behavior).kind {
        wolf.shake.dry();
    }
}
