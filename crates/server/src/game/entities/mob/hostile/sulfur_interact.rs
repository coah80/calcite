use super::super::ageable::{Ageable, feeding_seconds, lock_age_with_dandelion};
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is, interactive, sheared_by, wear_held};
use super::super::voice::{sound_effect, sound_id};
use super::super::{mob_mut, state};
use super::sulfur::{is_food, swallowable};
use super::sulfur_fuse::{can_explode, prime, primed};
use super::sulfur_life::{follow_age, swallowed};
use super::sulfur_swallow::{equip, shear};
use crate::game::entities::effect::{Heard, LevelPitch};
use crate::game::entities::entity::Entity;
use crate::game::entities::game_event;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::{BLOCKS, PLAYERS};

const SMALL_EAT_SOUND: &str = "minecraft:entity.small_sulfur_cube.eat";
const FLINT_AND_STEEL: &str = "minecraft:flint_and_steel";
const FIRE_CHARGE: &str = "minecraft:fire_charge";
const FLINT_AND_STEEL_SOUND: &str = "minecraft:item.flintandsteel.use";
const FIRE_CHARGE_SOUND: &str = "minecraft:item.firecharge.use";
const FLINT_AND_STEEL_PITCH: LevelPitch = LevelPitch::Uniform(0.8, 1.2);
const FIRE_CHARGE_PITCH: LevelPitch = LevelPitch::Triangle(0.2);
const SHEARS: &str = "minecraft:shears";
const TNT_DISABLED: &str = "block.minecraft.tnt.disabled";
const ENTITY_INTERACT: &str = "minecraft:entity_interact";

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if state(entity)?.baby() {
        return feed(entity, player).or_else(|| lock_age_with_dandelion(entity, player.held)).or_else(|| Some(Interacted::pass()));
    }
    if primed(entity) {
        return Some(Interacted::pass());
    }
    let igniter = held_is(player.held, FLINT_AND_STEEL) || held_is(player.held, FIRE_CHARGE);
    if can_explode(entity) && igniter {
        return Some(ignite(entity, player));
    }
    if held_is(player.held, SHEARS) && swallowed(entity) {
        return Some(shear_with(entity, player));
    }
    if swallowable(player.held) {
        return Some(swallow(entity, player));
    }
    super::super::aquatic::bucket_pickup(entity, player).or_else(|| Some(Interacted::pass()))
}

fn feed(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_food(player.held) {
        return None;
    }
    let mut effects = Vec::new();
    {
        let Entity { data, behavior, .. } = &mut *entity;
        let ageable = mob_mut(behavior).kind.ageable_mut()?;
        if Ageable::age_locked(data) {
            return None;
        }
        let seconds = feeding_seconds(-ageable.age);
        ageable.age_up(data, seconds, true);
    }
    follow_age(entity, true, &mut effects);
    let voicing = mob_mut(&mut entity.behavior).voicing();
    let position = entity.body.position;
    effects.extend(sound_effect(&entity.data, &mut entity.random, position, sound_id(SMALL_EAT_SOUND), &voicing));
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Used, effects })
}

fn ignite(entity: &mut Entity, player: &Interactor) -> Interacted {
    if !player.tnt_explodes {
        return Interacted { swing: None, held: Held::Kept, effects: vec![Effect::Overlay(player.uuid, TNT_DISABLED)] };
    }
    let mut effects = Vec::new();
    prime(entity, false, player.tnt_explodes, &mut effects);
    let worn = held_is(player.held, FLINT_AND_STEEL);
    effects.push(ignite_sound(entity, worn));
    let held = Held::SpentThenUsed { worn };
    Interacted { swing: Some(Swing::Server), held, effects }
}

fn ignite_sound(entity: &Entity, flint_and_steel: bool) -> Effect {
    let (sound, source, pitch) =
        if flint_and_steel { (FLINT_AND_STEEL_SOUND, PLAYERS, FLINT_AND_STEEL_PITCH) } else { (FIRE_CHARGE_SOUND, BLOCKS, FIRE_CHARGE_PITCH) };
    let position = entity.body.position.map(|axis| axis.floor() + 0.5);
    let step = Footstep { sound: sound_id(sound).into(), volume: 1.0, pitch: 1.0, position };
    Effect::LevelPitched(Heard { sound: step, source, entity: false, except: None }, pitch)
}

fn shear_with(entity: &mut Entity, player: &Interactor) -> Interacted {
    let shorn = state(entity).and_then(|mob| mob.equipment.get(calcite_items::EquipmentSlot::Body).cloned());
    let mut effects = Vec::new();
    shear(entity, &mut effects);
    effects.push(sheared_by(entity, player));
    effects.push(wear_held(player));
    if let Some(shorn) = shorn {
        effects.push(Effect::ShearedEquipment(player.uuid, Box::new(shorn)));
    }
    Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects }
}

fn swallow(entity: &mut Entity, player: &Interactor) -> Interacted {
    let mut effects = Vec::new();
    if !equip(entity, player.held, &mut effects) {
        return Interacted { swing: None, held: Held::Kept, effects };
    }
    effects.push(game_event(entity, ENTITY_INTERACT));
    Interacted { swing: Some(Swing::Server), held: Held::Consumed, effects }
}

pub fn can_shear(entity: &Entity) -> bool {
    interactive(entity) && swallowed(entity) && !primed(entity) && state(entity).is_some_and(|mob| !mob.baby())
}

pub fn sheared_by_dispenser(entity: &mut Entity) -> Option<Vec<Effect>> {
    if !interactive(entity) || !swallowed(entity) || primed(entity) {
        return None;
    }
    let mut effects = Vec::new();
    shear(entity, &mut effects);
    Some(effects)
}
