use calcite_ai::brain::MemoryKind;
use calcite_ai::brain::mobs::piglin::{ADMIRE_DURATION, ADMIRING_ITEM, ATE_RECENTLY, EAT_COOLDOWN, HUNTED_RECENTLY, TIME_BETWEEN_HUNTS};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_pathfinding::PathType;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::interact::{Held, Interacted, Interactor, Swing, held_is, stack_of};
use super::super::spawn::{Circumstances, SpawnReason, finalize_mob};
use super::super::spawn_gear::enchant_spawned_equipment;
use super::super::wearing::set_item_slot;
use super::super::{MobKind, MobState, add_effect, mob_mut, state};
use super::Nether;
use super::piglin::{
    ARMOR, BABY_CHANCE, CROSSBOW, CROSSBOW_CHANCE, GOLD_NUGGET, GOLDEN_SPEAR, GOLDEN_SWORD, Piglin, SPEAR_ODDS, is_barter_currency, is_food,
    is_loved,
};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::EffectInstance;
use calcite_data::effect_ids::NAUSEA;

const FIRE_IN_NEIGHBOR_MALUS: f32 = 16.0;
const FIRE_MALUS: f32 = -1.0;

fn piglin_of(mob: &mut MobState) -> &mut Piglin {
    match &mut mob.kind {
        MobKind::Nether(Nether::Piglin(piglin)) => piglin,
        _ => unreachable!("only piglins reach here"),
    }
}

pub fn constructed(mob: &mut MobState) {
    mob.can_pick_up_loot = true;
    mob.navigation.path.set_can_open_doors(true);
    mob.navigation.malus.set(PathType::FireInNeighbor, FIRE_IN_NEIGHBOR_MALUS);
    mob.navigation.malus.set(PathType::Fire, FIRE_MALUS);
}

pub fn is_piglin(entity: &Entity) -> bool {
    matches!(super::nether(entity), Some(Nether::Piglin(_)))
}

fn remember(mob: &mut MobState, memory: calcite_ai::brain::Memory<bool>, time_to_live: i64) {
    if let Some(thinker) = mob.thinker.as_deref_mut() {
        thinker.mind.memories.set_with_expiry(memory, true, time_to_live);
    }
}

fn has(mob: &MobState, kind: MemoryKind) -> bool {
    mob.thinker.as_deref().is_some_and(|thinker| thinker.mind.memories.has(kind))
}

pub fn finalize(entity: &mut Entity, spawn: &Circumstances, random: &mut impl RandomSource) {
    if !is_piglin(entity) {
        return;
    }
    if spawn.reason != SpawnReason::Structure {
        if random.next_float() < BABY_CHANCE {
            let Entity { data, behavior, .. } = &mut *entity;
            let MobState { kind, living, .. } = mob_mut(behavior);
            piglin_of_kind(kind).set_baby(true, data, &mut living.attributes);
        } else {
            let weapon = spawn_weapon(&mut entity.random);
            mob_mut(&mut entity.behavior).equipment.set(EquipmentSlot::MainHand, Some(weapon));
        }
    }
    let delay = sample_with(random, TIME_BETWEEN_HUNTS);
    let mob = mob_mut(&mut entity.behavior);
    remember(mob, HUNTED_RECENTLY, i64::from(delay));
    if !piglin_of(mob).baby {
        for (slot, name) in ARMOR {
            if random.next_float() < super::piglin::ARMOR_CHANCE {
                mob.equipment.set(slot, Some(stack_of(name)));
            }
        }
    }
    enchant_spawned_equipment(mob, random, &spawn.hazard);
    finalize_mob(entity, random);
}

fn piglin_of_kind(kind: &mut MobKind) -> &mut Piglin {
    match kind {
        MobKind::Nether(Nether::Piglin(piglin)) => piglin,
        _ => unreachable!("only piglins reach here"),
    }
}

fn sample_with(random: &mut impl RandomSource, (min, max): (i32, i32)) -> i32 {
    random.next_int_bounded(max - min + 1) + min
}

fn spawn_weapon(random: &mut LegacyRandom) -> ItemStack {
    if random.next_float() < CROSSBOW_CHANCE {
        return stack_of(CROSSBOW);
    }
    stack_of(if random.next_int_bounded(SPEAR_ODDS) == 0 { GOLDEN_SPEAR } else { GOLDEN_SWORD })
}

fn hold_in_off_hand(entity: &mut Entity, stack: ItemStack, effects: &mut Vec<Effect>) {
    if let Some(current) = state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::OffHand)).filter(|stack| !stack.is_empty()).cloned() {
        effects.push(Effect::Drop(current));
    }
    let currency = is_barter_currency(&stack);
    set_item_slot(entity, EquipmentSlot::OffHand, Some(stack), effects);
    let mob = mob_mut(&mut entity.behavior);
    mob.equipment.set_guaranteed_drop(EquipmentSlot::OffHand);
    if !currency {
        mob.persistence_required = true;
    }
}

fn stop_walking(mob: &mut MobState) {
    if let Some(thinker) = mob.thinker.as_deref_mut() {
        thinker.mind.memories.erase(MemoryKind::WalkTarget);
    }
    mob.navigation.path.stop();
}

fn can_admire(mob: &MobState, held: &ItemStack) -> bool {
    !has(mob, MemoryKind::AdmiringDisabled) && !has(mob, MemoryKind::AdmiringItem) && !mob.baby() && is_barter_currency(held)
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_piglin(entity) {
        return None;
    }
    let mob = state(entity)?;
    if !can_admire(mob, player.held) {
        return None;
    }
    let mut effects = Vec::new();
    hold_in_off_hand(entity, player.held.copy_with_count(1), &mut effects);
    let mob = mob_mut(&mut entity.behavior);
    remember(mob, ADMIRING_ITEM, i64::from(ADMIRE_DURATION));
    stop_walking(mob);
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects })
}

pub fn wants_to_pick_up(entity: &Entity, stack: &ItemStack) -> bool {
    let Some(mob) = state(entity) else {
        return false;
    };
    let MobKind::Nether(Nether::Piglin(piglin)) = &mob.kind else {
        return false;
    };
    let replaces = super::super::wearing::can_replace(mob, stack, super::super::wearing::slot_for_item(entity, stack));
    let memories = mob.thinker.as_deref().map(|thinker| &thinker.mind.memories);
    piglin.wants_to_pick_up(stack, memories, mob.equipment.get(EquipmentSlot::OffHand), replaces)
}

pub fn pickup_count(stack: &ItemStack) -> i32 {
    if held_is(stack, GOLD_NUGGET) { stack.count } else { 1 }
}

pub fn pick_up(entity: &mut Entity, item: i32, stack: &ItemStack, effects: &mut Vec<Effect>) -> bool {
    if !is_piglin(entity) {
        return false;
    }
    effects.push(Effect::ThrownPickup(item));
    stop_walking(mob_mut(&mut entity.behavior));
    let taken = stack.copy_with_count(pickup_count(stack));
    effects.push(Effect::PickedUp(item, taken.count));
    if is_loved(&taken) {
        let mob = mob_mut(&mut entity.behavior);
        if let Some(thinker) = mob.thinker.as_deref_mut() {
            thinker.mind.memories.erase(MemoryKind::TimeTryingToReachAdmireItem);
        }
        hold_in_off_hand(entity, taken, effects);
        remember(mob_mut(&mut entity.behavior), ADMIRING_ITEM, i64::from(ADMIRE_DURATION));
        return true;
    }
    let mob = mob_mut(&mut entity.behavior);
    if is_food(&taken) && !has(mob, MemoryKind::AteRecently) {
        remember(mob, ATE_RECENTLY, EAT_COOLDOWN);
        return true;
    }
    if super::super::wearing::equip_item_if_possible(entity, &taken, effects).is_some() {
        return true;
    }
    let left = piglin_of(mob_mut(&mut entity.behavior)).inventory.add(&taken);
    effects.push(Effect::PiglinLeftover(left.map(Box::new)));
    true
}

pub fn drop_inventory(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_piglin(entity) {
        return;
    }
    let stored: Vec<ItemStack> = piglin_of(mob_mut(&mut entity.behavior)).inventory.slots_mut().iter_mut().filter_map(Option::take).collect();
    effects.extend(stored.into_iter().filter(|stack| !stack.is_empty()).map(Effect::Drop));
}

pub fn converted(from: &Entity, to: &mut Entity, effects: &mut Vec<Effect>) {
    if is_piglin(from) || super::is_brute(from) {
        add_effect(to, EffectInstance::new(NAUSEA, super::piglin::NAUSEA_TICKS, 0, false, true), effects);
    }
}
