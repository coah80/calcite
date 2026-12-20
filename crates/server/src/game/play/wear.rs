use crate::outbox::Outbox;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play;

use super::PlayListener;
use super::breaking::item_name;
use super::scores::Scores;
use super::sight::Signal;
use crate::game::enchanted_conditions::tool_checks;
use crate::game::send;
use crate::game::Shared;
use super::combat::Arena;

const BROKEN: &str = "minecraft:broken";

pub struct Wear<'a, 'b> {
    pub shared: &'a Shared,
    pub commands: &'a Outbox,
    pub scores: &'a mut Scores<'b>,
}

pub fn break_event(slot: EquipmentSlot) -> u8 {
    match slot {
        EquipmentSlot::MainHand => 47,
        EquipmentSlot::OffHand => 48,
        EquipmentSlot::Head => 49,
        EquipmentSlot::Chest => 50,
        EquipmentSlot::Feet => 52,
        EquipmentSlot::Legs => 51,
        EquipmentSlot::Body => 65,
        EquipmentSlot::Saddle => 68,
    }
}

impl PlayListener {
    pub(in crate::game) fn wear_stack(&mut self, stack: &mut ItemStack, amount: i32, arena: &mut Arena) -> Option<ItemStack> {
        if !stack.is_damageable() || self.has_infinite_materials() {
            return None;
        }
        let amount = if amount > 0 { stack.durability_change(amount, &mut tool_checks(&arena.shared.world.levels[self.level], stack)) } else { amount };
        if amount == 0 {
            return None;
        }
        let damage = stack.damage_value().saturating_add(amount);
        self.trigger(arena, |advancements, rewards| advancements.item_durability_changed(stack, damage, rewards));
        stack.set_damage_value(damage);
        if !stack.is_broken() {
            return None;
        }
        let broken = stack.clone();
        if arena.shared.inventory_hooks.broken {
            self.signal(Signal::BrokenItem(Box::new(broken.copy_with_count(1))));
        }
        stack.count -= 1;
        Some(broken)
    }

    pub(super) fn hurt_and_break(&mut self, stack: &mut ItemStack, amount: i32, slot: EquipmentSlot, wear: &mut Wear) {
        let mut arena = Arena { commands: wear.commands, shared: wear.shared, scores: &mut *wear.scores };
        if let Some(broken) = self.wear_stack(stack, amount, &mut arena) {
            self.equipment_broken(&broken, slot, wear.commands, wear.scores);
        }
    }

    pub(in crate::game) fn equipment_broken(&mut self, broken: &ItemStack, slot: EquipmentSlot, commands: &Outbox, scores: &mut Scores) {
        let packet = play::entity_event(self.entity_id, break_event(slot));
        self.signal(Signal::ToTrackers(packet.clone()));
        send(commands, packet);
        for modifier in broken.modifiers(slot) {
            self.attributes.remove_modifier(modifier.attribute, &modifier.id);
        }
        self.stop_location_effects_of(slot, broken);
        self.award_named_stat(BROKEN, item_name(broken.item), 1, commands, scores);
    }

    pub(in crate::game) fn hurt_equipped(&mut self, slot: EquipmentSlot, amount: i32, wear: &mut Wear) {
        let Some(mut stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
            return;
        };
        self.hurt_and_break(&mut stack, amount, slot, wear);
        self.inventory.set_item_by_slot(slot, Some(stack));
    }
}
