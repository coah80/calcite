use calcite_items::{EquipmentSlot, Value};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::ageable::in_item_tag;
use super::super::interact::{Held, Interacted, Interactor, Swing, animal_interact, dye_use};
use super::super::living::{can_heal_naturally, health, set_health};
use super::super::wearing::{equippable_in_slot, set_item_slot};
use super::super::{MobKind, mob_mut};
use super::pet::{self, set_owner};
use super::{Fauna, wolf};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::{NEUTRAL, sound_id};

const COLLAR_DYES: &str = "minecraft:wolf_collar_dyes";
const DYE: &str = "minecraft:dye";
const TAMING_ODDS: i32 = 3;
const HEALING_FACTOR: f32 = 2.0;
const DEFAULT_HEAL: f32 = 2.0;
const REPAIR_FRACTION: f32 = 0.125;
const REPAIR_SOUND: &str = "minecraft:item.wolf_armor.repair";
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

fn done(swing: Swing, held: Held, effects: Vec<Effect>) -> Option<Interacted> {
    Some(Interacted { swing: Some(swing), held, effects })
}

pub fn owned_by(entity: &Entity, player: &Interactor) -> bool {
    pet::owner(&entity.data) == Some(player.uuid)
}

fn baby(entity: &Entity) -> bool {
    super::super::state(entity).is_some_and(|mob| mob.baby())
}

fn body_armor(entity: &Entity) -> Option<&calcite_items::ItemStack> {
    super::super::state(entity)?.equipment.get(EquipmentSlot::Body)
}

pub(super) fn dye_of(stack: &calcite_items::ItemStack) -> Option<i32> {
    match stack.component(DYE) {
        Some(Value::Enum(dye)) => Some(i32::from(*dye)),
        _ => None,
    }
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let Behavior::Mob(mob) = &entity.behavior else {
        return None;
    };
    match &mob.kind {
        MobKind::Fauna(Fauna::Bee(_)) => return super::bee::feed_flower(entity, player),
        MobKind::Fauna(Fauna::Cat(_)) => return Some(super::feline_care::cat_interact(entity, player)),
        MobKind::Fauna(Fauna::Ocelot(_)) => return Some(super::feline_care::ocelot_interact(entity, player)),
        MobKind::Fauna(Fauna::Parrot(_)) => return Some(super::parrot_care::parrot_interact(entity, player)),
        MobKind::Fauna(Fauna::Panda(_)) => return Some(super::panda_care::panda_interact(entity, player)),
        _ => {}
    }
    let MobKind::Fauna(Fauna::Wolf(_)) = &mob.kind else {
        return None;
    };
    if !pet::is_tame(&entity.data) {
        return Some(wild(entity, player));
    }
    Some(tame(entity, player))
}

fn wild(entity: &mut Entity, player: &Interactor) -> Interacted {
    if !player.held.is_empty() && wolf::is_bone(player.held.item) && !wolf::angry(&entity.data, player.game_time) {
        let effects = try_to_tame(entity, player);
        return Interacted { swing: Some(Swing::Server), held: Held::Consumed, effects };
    }
    animal_interact(entity, player)
}

fn apply_taming(entity: &mut Entity, owner: u128) {
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    wolf::set_tame(data, &mut mob.living, true);
    set_owner(data, Some(owner));
    mob.navigation.path.stop();
    mob.target = None;
    if let MobKind::Fauna(Fauna::Wolf(wolf)) = &mut mob.kind {
        wolf.pet.ordered_to_sit = true;
    }
}

fn try_to_tame(entity: &mut Entity, player: &Interactor) -> Vec<Effect> {
    let tamed = entity.random.next_int_bounded(TAMING_ODDS) == 0;
    let mut effects = Vec::new();
    if tamed && player.tame_event {
        effects.push(Effect::tame(player.uuid, apply_taming));
        return effects;
    }
    if tamed {
        apply_taming(entity, player.uuid);
        effects.push(Effect::Tamed(player.uuid));
    }
    effects.push(Effect::ToTrackers(play::entity_event(entity.id, pet::taming_event(tamed))));
    effects
}

fn tame(entity: &mut Entity, player: &Interactor) -> Interacted {
    let held = player.held;
    let heals = super::super::state(entity).is_some_and(|mob| can_heal_naturally(&entity.data, &mob.living));
    if !held.is_empty() && wolf::is_food(held.item) && heals {
        feed(entity, held, HEALING_FACTOR, DEFAULT_HEAL);
        return Interacted { swing: Some(Swing::Predicted), held: Held::Used, effects: Vec::new() };
    }
    let owned = owned_by(entity, player);
    let collar_dye = !held.is_empty() && in_item_tag(held.item, COLLAR_DYES);
    if collar_dye && owned {
        if let Some(recolored) = recolor(entity, player) {
            return recolored;
        }
    } else {
        if let Some(worn) = equip_armor(entity, player, owned) {
            return worn;
        }
        if let Some(repaired) = repair_armor(entity, player, owned) {
            return repaired;
        }
    }
    let result = animal_interact(entity, player);
    if result.swing.is_some() || !owned {
        return result;
    }
    toggle_sitting(entity);
    Interacted { swing: Some(Swing::Predicted), held: Held::Free, effects: result.effects }
}

pub fn feed(entity: &mut Entity, held: &calcite_items::ItemStack, healing_factor: f32, default_heal: f32) {
    let heal = held.food().map_or(default_heal, |food| healing_factor * food.nutrition as f32);
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let health = health(data);
    if health > 0.0 {
        set_health(data, &mob.living, health + heal);
    }
}

fn recolor(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let color = dye_of(player.held)?;
    if color == wolf::collar_color(&entity.data) {
        return None;
    }
    let sound = dye_use(entity, Some(player.uuid));
    wolf::set_collar_color(&mut entity.data, color);
    done(Swing::Predicted, Held::Consumed, vec![sound])
}

fn equip_armor(entity: &mut Entity, player: &Interactor, owned: bool) -> Option<Interacted> {
    let held = player.held;
    let fits = equippable_in_slot(entity, held, EquipmentSlot::Body) && body_armor(entity).is_none() && owned && !baby(entity);
    if !fits {
        return None;
    }
    let mut effects = Vec::new();
    set_item_slot(entity, EquipmentSlot::Body, Some(held.copy_with_count(1)), &mut effects);
    mob_mut(&mut entity.behavior).equipment.set_guaranteed_drop(EquipmentSlot::Body);
    done(Swing::Predicted, Held::Consumed, effects)
}

fn repair_armor(entity: &mut Entity, player: &Interactor, owned: bool) -> Option<Interacted> {
    let armor = body_armor(entity)?;
    let repairs = pet::in_sitting_pose(&entity.data) && owned && armor.is_damaged() && armor.is_valid_repair_item(player.held);
    if !repairs {
        return None;
    }
    let mut armor = armor.clone();
    let repair_unit = (armor.max_damage() as f32 * REPAIR_FRACTION) as i32;
    armor.set_damage_value((armor.damage_value() - repair_unit).max(0));
    mob_mut(&mut entity.behavior).equipment.set(EquipmentSlot::Body, Some(armor));
    let mut left = player.held.clone();
    left.count -= 1;
    let sound = Footstep { sound: sound_id(REPAIR_SOUND).into(), volume: SOUND_VOLUME, pitch: SOUND_PITCH, position: entity.body.position };
    let effects = if entity.data.boolean(crate::game::entities::data::SILENT) {
        Vec::new()
    } else {
        vec![Effect::Sound(sound, NEUTRAL)]
    };
    done(Swing::Predicted, Held::Swapped(Some(left).filter(|stack| stack.count > 0)), effects)
}

fn toggle_sitting(entity: &mut Entity) {
    let mob = mob_mut(&mut entity.behavior);
    if let MobKind::Fauna(Fauna::Wolf(wolf)) = &mut mob.kind {
        wolf.pet.ordered_to_sit = !wolf.pet.ordered_to_sit;
    }
    mob.living.jumping = false;
    mob.navigation.path.stop();
    mob.target = None;
}
