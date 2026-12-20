use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::equipment::{count_limit, is_armor};
use super::living::health;
use super::view::MobCtx;
use super::{MobKind, MobState, mob_mut, pig};
use crate::game::entities::{Entities, HeldStep, game_event};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use super::drop_chance::equipment_drop_chance;
use super::hurt::Place;
use crate::game::enchanted::worn_value_enchantments as worn_with_values;
use crate::game::play::{DamageSource, equip_sound_on, held_equip_sound};
use crate::world::World;

const PICKUP_REACH: [f64; 3] = [1.0, 0.0, 1.0];
const EQUIP_VOLUME: f32 = 1.0;
const EQUIP_PITCH: f32 = 1.0;
const PREVENT_EQUIPMENT_DROP: &str = "minecraft:prevent_equipment_drop";
const DAMAGE_MARGIN: i32 = 3;
const EQUIP: &str = "minecraft:equip";
const UNEQUIP: &str = "minecraft:unequip";

impl MobKind {
    fn can_use_slot(&self, slot: EquipmentSlot, alive: bool, baby: bool) -> bool {
        match self {
            MobKind::Pig(_) => pig::can_use_slot(slot, alive, baby),
            MobKind::Nether(nether) if nether.saddles() => pig::can_use_slot(slot, alive, baby),
            MobKind::Nether(_) => true,
            MobKind::Equine(_) => true,
            MobKind::ArmorStand(stand) => stand.can_use_slot(slot),
            MobKind::HappyGhast(_) => grown_body_slot(slot, alive, baby),
            MobKind::Hostile(super::hostile::Hostile::Cube(cube)) if cube.sulfur().is_some() => grown_body_slot(slot, alive, baby),
            MobKind::Cow(_)
            | MobKind::Mooshroom(_)
            | MobKind::Sheep(_)
            | MobKind::Chicken(_)
            | MobKind::Rabbit(_)
            | MobKind::Armadillo(_)
            | MobKind::Goat(_) | MobKind::Sniffer(_)
            | MobKind::Frog(_)
            | MobKind::Axolotl(_) | MobKind::Nautilus(_)
            | MobKind::Aquatic(_)
            | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_)
            | MobKind::Fauna(_)
            | MobKind::Villager(_) | MobKind::Trader(_)
            | MobKind::Allay(_)
            | MobKind::Mannequin(_) => true,
        }
    }

    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot, can_pick_up_loot: bool, tamed: bool) -> bool {
        match self {
            MobKind::Pig(_) => slot == EquipmentSlot::Saddle || can_pick_up_loot,
            MobKind::Nether(nether) => nether.saddles() && slot == EquipmentSlot::Saddle || can_pick_up_loot,
            MobKind::Equine(_) => matches!(slot, EquipmentSlot::Body | EquipmentSlot::Saddle) && tamed || can_pick_up_loot,
            MobKind::Nautilus(_) => matches!(slot, EquipmentSlot::Body | EquipmentSlot::Saddle) || can_pick_up_loot,
            MobKind::ArmorStand(_) | MobKind::Mannequin(_) => true,
            MobKind::Allay(_) => false,
            MobKind::HappyGhast(_) => slot == EquipmentSlot::Body,
            MobKind::Fauna(super::fauna::Fauna::Panda(_) | super::fauna::Fauna::Fox(_)) | MobKind::Aquatic(super::aquatic::Aquatic::Dolphin(_)) => {
                slot == EquipmentSlot::MainHand && can_pick_up_loot
            }
            MobKind::Hostile(super::hostile::Hostile::Cube(cube)) if cube.sulfur().is_some() => slot == EquipmentSlot::Body,
            MobKind::Cow(_)
            | MobKind::Mooshroom(_)
            | MobKind::Sheep(_)
            | MobKind::Chicken(_)
            | MobKind::Rabbit(_)
            | MobKind::Armadillo(_)
            | MobKind::Goat(_) | MobKind::Sniffer(_)
            | MobKind::Frog(_)
            | MobKind::Axolotl(_)
            | MobKind::Aquatic(_)
            | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_)
            | MobKind::Fauna(_)
            | MobKind::Villager(_) | MobKind::Trader(_) => can_pick_up_loot,
        }
    }

    fn saddle_sound(&self) -> Option<u32> {
        let slot = EquipmentSlot::Saddle;
        match self {
            MobKind::Pig(_) => pig::equip_sound(slot),
            MobKind::Nether(nether) => nether.equip_sound(slot),
            MobKind::Equine(equine) => super::equine::equip_sound(equine.breed, slot),
            MobKind::Cow(_)
            | MobKind::Mooshroom(_)
            | MobKind::Sheep(_)
            | MobKind::Chicken(_)
            | MobKind::Rabbit(_)
            | MobKind::Armadillo(_)
            | MobKind::Goat(_) | MobKind::Sniffer(_)
            | MobKind::Frog(_)
            | MobKind::Axolotl(_) | MobKind::Nautilus(_)
            | MobKind::Aquatic(_)
            | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_)
            | MobKind::Fauna(_)
            | MobKind::Villager(_) | MobKind::Trader(_) | MobKind::Allay(_)
            | MobKind::HappyGhast(_)
            | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => None,
        }
    }
}

fn alive(entity: &Entity) -> bool {
    !entity.removed && health(&entity.data) > 0.0
}

fn grown_body_slot(slot: EquipmentSlot, alive: bool, baby: bool) -> bool {
    slot != EquipmentSlot::Body || alive && !baby
}

pub fn can_use_slot(entity: &Entity, slot: EquipmentSlot) -> bool {
    if super::equine::equine(entity).is_some() {
        return super::equine::can_use_slot(entity, slot, alive(entity));
    }
    let mob = super::state(entity).expect("only mobs wear equipment");
    if let MobKind::Nautilus(_) = mob.kind {
        return super::nautilus::Nautilus::can_use_slot(slot, alive(entity), mob.baby(), super::fauna::is_tame(&entity.data));
    }
    mob.kind.can_use_slot(slot, alive(entity), mob.baby())
}

pub fn slot_for_item(entity: &Entity, stack: &ItemStack) -> EquipmentSlot {
    match stack.equippable() {
        Some(equippable) if can_use_slot(entity, equippable.slot) => equippable.slot,
        _ => EquipmentSlot::MainHand,
    }
}

pub fn is_saddled(entity: &Entity) -> bool {
    let saddle = super::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::Saddle));
    saddle.is_some_and(|saddle| equippable_in_slot(entity, saddle, EquipmentSlot::Saddle))
}

pub fn equippable_in_slot(entity: &Entity, stack: &ItemStack, slot: EquipmentSlot) -> bool {
    match stack.equippable() {
        None => slot == EquipmentSlot::MainHand && can_use_slot(entity, EquipmentSlot::MainHand),
        Some(equippable) => {
            slot == equippable.slot && can_use_slot(entity, slot) && equippable.can_be_equipped_by(entity.kind as u32)
        }
    }
}

struct Equipped<'a> {
    sounding: Option<&'a ItemStack>,
    event: &'static str,
}

fn equipped<'a>(old: Option<&ItemStack>, stack: Option<&'a ItemStack>, slot: EquipmentSlot, first_tick: bool) -> Option<Equipped<'a>> {
    let same = match (old, stack) {
        (Some(old), Some(new)) => old.same_item_same_components(new),
        (old, new) => old.is_none() && new.is_none(),
    };
    if same || first_tick {
        return None;
    }
    let equipped_slot = stack.and_then(ItemStack::equippable).map(|equippable| equippable.slot);
    Some(Equipped { sounding: stack.filter(|_| equipped_slot == Some(slot)), event: if equipped_slot.is_some() { EQUIP } else { UNEQUIP } })
}

pub fn set_item_slot(entity: &mut Entity, slot: EquipmentSlot, stack: Option<ItemStack>, effects: &mut Vec<Effect>) {
    let first_tick = entity.tick_count == 0;
    let old = mob_mut(&mut entity.behavior).equipment.set(slot, stack.clone());
    super::hostile::reassess_weapon_goal(mob_mut(&mut entity.behavior));
    let Some(change) = equipped(old.as_ref(), stack.as_ref(), slot, first_tick) else {
        return;
    };
    if let Some(stack) = change.sounding {
        play_equip_sound(entity, slot, stack, effects);
    }
    effects.push(game_event(entity, change.event));
}

impl MobCtx<'_> {
    pub(super) fn set_item_slot(&mut self, slot: EquipmentSlot, stack: Option<ItemStack>) {
        let old = self.equipment.set(slot, stack.clone());
        let Some(change) = equipped(old.as_ref(), stack.as_ref(), slot, self.tick_count == 0) else {
            return;
        };
        let sound = change.sounding.filter(|_| !self.data.boolean(SILENT)).and_then(|stack| stack.equippable()?.sound).map(held_equip_sound);
        if let Some(sound) = sound {
            self.random.next_long();
            self.effects.push(HeldStep { sound, volume: EQUIP_VOLUME, pitch: EQUIP_PITCH, position: self.me.body.position }.effect(self.sound_source));
        }
        self.own_event(change.event);
    }
}

fn play_equip_sound(entity: &mut Entity, slot: EquipmentSlot, stack: &ItemStack, effects: &mut Vec<Effect>) {
    if entity.data.boolean(SILENT) {
        return;
    }
    let Some(sound) = stack.equippable().and_then(|equippable| equippable.sound) else {
        return;
    };
    let position = entity.body.position;
    let saddle = super::nautilus::saddle_sound(entity, slot).or_else(|| super::state(entity).and_then(|mob| mob.kind.saddle_sound()));
    let sound = equip_sound_on(slot, sound, saddle);
    let Entity { random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    random.next_long();
    effects.push(HeldStep { sound, volume: EQUIP_VOLUME, pitch: EQUIP_PITCH, position }.effect(mob.sound_source()));
}

pub fn can_equip_with_dispenser(entity: &Entity, stack: &ItemStack) -> bool {
    let Some(mob) = super::state(entity) else {
        return false;
    };
    let Some(equippable) = stack.equippable().filter(|equippable| equippable.dispensable) else {
        return false;
    };
    let slot = equippable.slot;
    alive(entity)
        && can_use_slot(entity, slot)
        && equippable.can_be_equipped_by(entity.kind as u32)
        && mob.equipment.get(slot).is_none_or(ItemStack::is_empty)
        && mob.kind.can_dispenser_equip_into_slot(slot, mob.can_pick_up_loot, super::equine::is_tamed(entity))
}

pub fn equip_with_dispenser(entity: &mut Entity, stack: ItemStack, effects: &mut Vec<Effect>) {
    let slot = slot_for_item(entity, &stack);
    set_item_slot(entity, slot, Some(stack), effects);
    let mob = mob_mut(&mut entity.behavior);
    if mob.kind.is_mob() {
        mob.equipment.set_guaranteed_drop(slot);
        mob.persistence_required = true;
    }
}

pub(super) fn can_replace(mob: &MobState, stack: &ItemStack, slot: EquipmentSlot) -> bool {
    if let MobKind::Nether(super::nether::Nether::Piglin(_)) = mob.kind {
        return super::nether::piglin_can_replace(&mob.equipment, &mob.living.attributes, stack, slot, mob.baby());
    }
    !mob.kind.keeps_held(mob.equipment.get(slot)) && mob.equipment.can_replace(&mob.living.attributes, stack, slot, mob.kind.preferred_weapons())
}

fn pickup_slot(entity: &Entity, stack: &ItemStack) -> Option<EquipmentSlot> {
    let mut slot = slot_for_item(entity, stack);
    if !equippable_in_slot(entity, stack, slot) {
        return None;
    }
    let mob = super::state(entity).expect("only mobs equip items");
    let mut replace = can_replace(mob, stack, slot);
    if is_armor(slot) && !replace {
        slot = EquipmentSlot::MainHand;
        replace = mob.equipment.get(slot).is_none();
    }
    replace.then_some(slot)
}

pub(super) fn equip_item_if_possible(entity: &mut Entity, stack: &ItemStack, effects: &mut Vec<Effect>) -> Option<ItemStack> {
    let slot = pickup_slot(entity, stack)?;
    let Entity { random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    if let Some(current) = mob.equipment.get(slot).cloned()
        && mob.equipment.drop_roll(slot, random)
    {
        effects.push(Effect::Drop(current));
    }
    let mut to_equip = stack.clone();
    if let Some(limit) = count_limit(slot) {
        to_equip = to_equip.split(limit);
    }
    set_item_slot(entity, slot, Some(to_equip.clone()), effects);
    let mob = mob_mut(&mut entity.behavior);
    mob.equipment.set_guaranteed_drop(slot);
    mob.persistence_required = true;
    Some(to_equip)
}

fn wants_to_pick_up(entity: &Entity, stack: &ItemStack, world: &World) -> bool {
    let mob = super::state(entity).expect("only mobs pick up loot");
    match &mob.kind {
        MobKind::Zombie(zombie) => zombie.wants_to_pick_up(stack, entity.vehicle.is_some()),
        MobKind::Allay(allay) => super::allay::wants_to_pick_up(allay, super::allay::holding(mob), world.rules.boolean(MOB_GRIEFING), stack),
        MobKind::Villager(villager) => super::villager::wants_to_pick_up(villager, &entity.data, stack),
        MobKind::Fauna(_) if super::fauna::is_fox(entity) => super::fauna::fox_can_hold(entity, stack),
        MobKind::Nether(super::nether::Nether::Piglin(_)) => super::nether::piglin_wants_to_pick_up(entity, stack),
        MobKind::Nether(super::nether::Nether::Brute(_)) => super::nether::brute_wants_to_pick_up(stack),
        _ if super::hostile::is_sulfur(mob) => super::hostile::sulfur_can_hold(mob, stack),
        kind => loot_rule(kind)(stack),
    }
}

fn holds_anything(_stack: &ItemStack) -> bool {
    true
}

fn holds_nothing(_stack: &ItemStack) -> bool {
    false
}

pub(super) fn loot_rule(kind: &MobKind) -> fn(&ItemStack) -> bool {
    match kind {
        MobKind::Villager(_) | MobKind::Trader(_) | MobKind::Allay(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => holds_nothing,
        MobKind::Hostile(super::hostile::Hostile::Skeleton(skeleton)) => skeleton.loot_rule(),
        MobKind::Zombie(_)
        | MobKind::Pig(_)
        | MobKind::Cow(_)
        | MobKind::Mooshroom(_)
        | MobKind::Sheep(_)
        | MobKind::Chicken(_)
        | MobKind::Rabbit(_)
        | MobKind::Armadillo(_)
        | MobKind::Goat(_) | MobKind::Sniffer(_)
        | MobKind::Frog(_)
        | MobKind::Axolotl(_) | MobKind::Nautilus(_)
        | MobKind::Aquatic(_)
        | MobKind::Fauna(_)
        | MobKind::Equine(_)
        | MobKind::Hostile(_)
        | MobKind::Raider(_)
        | MobKind::Guardian(_)
        | MobKind::Bat(_)
        | MobKind::Golem(_) | MobKind::Nether(_) | MobKind::HappyGhast(_) => holds_anything,
    }
}

pub fn can_pick_up_loot(mob: &MobState) -> bool {
    match mob.kind {
        MobKind::Allay(_) => super::allay::can_pick_up_loot(mob),
        _ if super::hostile::is_sulfur(mob) => mob.equipment.get(EquipmentSlot::Body).is_none(),
        _ => mob.can_pick_up_loot,
    }
}

pub fn pick_up_loot(entity: &mut Entity, store: &Entities, (world, level): (&World, usize), effects: &mut Vec<Effect>) {
    let mob = super::state(entity).expect("only mobs pick up loot");
    if !can_pick_up_loot(mob) || !alive(entity) || mob.combat.dead || !world.rules.boolean(MOB_GRIEFING) {
        return;
    }
    let reach = if super::allay::is_allay(entity) { super::allay::PICKUP_REACH } else { PICKUP_REACH };
    let area = entity.size().area(entity.body.position).inflate(reach);
    for id in store.search(&area) {
        let Some(item) = store.get(id) else {
            continue;
        };
        let Behavior::Item(state) = &item.behavior else {
            continue;
        };
        if item.removed || state.stack.is_empty() || state.pickup_delay > 0 || !wants_to_pick_up(entity, &state.stack, world) || super::raider::refuses_pickup(entity, &state.stack) {
            continue;
        }
        if world.plugin_pickups {
            effects.push(Effect::TryPickup(id));
        } else {
            pick_up_item(entity, id, &state.stack, world, level, effects);
        }
    }
}

pub(in crate::game::entities) fn pickup_remaining(entity: &Entity, stack: &ItemStack, world: &World) -> Option<i32> {
    let mob = super::state(entity)?;
    if !can_pick_up_loot(mob) || !alive(entity) || !wants_to_pick_up(entity, stack, world) { return None; }
    let limit = match &mob.kind {
        MobKind::Allay(allay) => allay.inventory.as_ref().map(|held| held.max_stack_size() - held.count),
        MobKind::Villager(villager) => {
            let mut space = 0;
            for slot in villager.inventory.stacks() {
                let Some(held) = slot else { return Some(0) };
                if held.same_item_same_components(stack) { space += (held.max_stack_size() - held.count).max(0); }
            }
            Some(space)
        }
        MobKind::Fauna(_) if super::fauna::is_fox(entity) => Some(1),
        MobKind::Nether(super::nether::Nether::Piglin(_)) => Some(super::nether::piglin_pickup_count(stack)),
        _ if super::hostile::is_sulfur(mob) => Some(1),
        MobKind::Aquatic(_) | MobKind::Fauna(_) | MobKind::Raider(_) => None,
        _ => count_limit(pickup_slot(entity, stack)?),
    };
    let taken = limit.unwrap_or(stack.count).min(stack.count);
    (taken > 0).then_some(stack.count - taken)
}

pub(in crate::game::entities) fn pick_up_item(entity: &mut Entity, id: i32, stack: &ItemStack, world: &World, level: usize, effects: &mut Vec<Effect>) {
    if super::raider::take_raid_banner(entity, id, stack, &world.levels[level], effects) { return; }
    if super::allay::is_allay(entity) {
        if let Some(count) = super::allay::pick_up(entity, stack, world.rules.boolean(MOB_GRIEFING)) {
            effects.extend([Effect::ThrownPickup(id), Effect::PickedUp(id, count)]);
        }
        return;
    }
    if let Some(villager) = super::villager_of_mut(entity) {
        let left = villager.inventory.add(stack).map_or(0, |left| left.count);
        effects.extend([Effect::ThrownPickup(id), Effect::PickedUp(id, stack.count - left)]);
        return;
    }
    if super::fauna::fox_pick_up(entity, id, stack, effects).is_some()
        || super::fauna::panda_pick_up(entity, id, stack, effects).is_some()
        || super::nether::piglin_pick_up(entity, id, stack, effects)
        || super::hostile::sulfur_pick_up(entity, id, stack, effects)
    {
        return;
    }
    if let Some(taken) = super::aquatic::dolphin_pick_up(entity, id, stack, effects) {
        effects.extend(taken.map(|count| Effect::PickedUp(id, count)));
    } else if let Some(equipped) = equip_item_if_possible(entity, stack, effects) {
        effects.extend([Effect::ThrownPickup(id), Effect::PickedUp(id, equipped.count)]);
    }
}

pub fn pick_up_banner(entity: &mut Entity, item: i32, stack: &ItemStack, level: &crate::world::Level, effects: &mut Vec<Effect>) {
    if super::raider::take_raid_banner(entity, item, stack, level, effects) || super::raider::refuses_pickup(entity, stack) {
        return;
    }
    if let Some(equipped) = equip_item_if_possible(entity, stack, effects) {
        effects.extend([Effect::ThrownPickup(item), Effect::PickedUp(item, equipped.count)]);
    }
}

pub fn drop_custom_death_loot(entity: &mut Entity, source: &DamageSource, place: &Place, killed_by_player: bool, effects: &mut Vec<Effect>) {
    for slot in EquipmentSlot::VALUES {
        let Entity { random, behavior, .. } = &mut *entity;
        let mob: &mut MobState = mob_mut(behavior);
        let chance = mob.equipment.drop_chance(slot);
        if chance == 0.0 {
            continue;
        }
        let chance = equipment_drop_chance(source, place, chance);
        let preserve = mob.equipment.is_preserved(slot);
        let Some(mut stack) = mob.equipment.get(slot).cloned() else {
            continue;
        };
        if stack.has_enchantment_effect(PREVENT_EQUIPMENT_DROP) || !(killed_by_player || preserve) || random.next_float() >= chance {
            continue;
        }
        if !preserve && stack.is_damageable() {
            let max = stack.max_damage();
            let spread = random.next_int_bounded((max - DAMAGE_MARGIN).max(1));
            stack.set_damage_value(max - random.next_int_bounded(1 + spread));
        }
        effects.push(Effect::Drop(stack));
        set_item_slot(entity, slot, None, effects);
    }
}

pub fn worn_value_enchantments(entity: &Entity) -> Vec<(u32, i32)> {
    super::state(entity).map_or_else(Vec::new, |mob| worn_with_values(|slot| mob.equipment.get(slot)))
}
