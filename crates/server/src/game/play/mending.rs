use calcite_data::enchantment_attributes;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::PlayListener;
use crate::game::Shared;
use crate::game::enchanted::{item_scene, weapon_value};
use crate::game::enchanted_conditions::tool_checks;

const REPAIR_WITH_XP: &str = "minecraft:repair_with_xp";

fn repairs(stack: &ItemStack, slot: EquipmentSlot) -> usize {
    stack.enchantments_in(slot).into_iter().filter(|(enchantment, _)| enchantment_attributes(*enchantment).effect_kinds.contains(&REPAIR_WITH_XP)).count()
}

impl PlayListener {
    fn mending_slots(&self) -> Vec<EquipmentSlot> {
        let mut slots = Vec::new();
        for slot in EquipmentSlot::VALUES {
            if let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| stack.is_damaged()) {
                slots.extend(std::iter::repeat_n(slot, repairs(stack, slot)));
            }
        }
        slots
    }

    pub(super) fn repair_with_experience(&mut self, amount: i32, shared: &Shared) -> i32 {
        let slots = self.mending_slots();
        if slots.is_empty() {
            if shared.world.levels[self.level].plugin_events.smp.xp {
                self.smp_action(move |game, id, _| game.give_orb_experience(id, amount));
                return 0;
            }
            return amount;
        }
        let slot = slots[self.random.next_int_bounded(slots.len() as i32) as usize];
        let Some(mut stack) = self.inventory.item_by_slot(slot).cloned() else {
            return 0;
        };
        let to_repair = (weapon_value(&stack, REPAIR_WITH_XP, &item_scene(stack.item), &mut tool_checks(&shared.world.levels[self.level], &stack), amount as f32) as i32).max(0);
        let repair = to_repair.min(stack.damage_value());
        stack.set_damage_value(stack.damage_value() - repair);
        self.inventory.set_item_by_slot(slot, Some(stack));
        if repair <= 0 {
            return 0;
        }
        let remaining = amount - repair * amount / to_repair;
        if remaining > 0 { self.repair_with_experience(remaining, shared) } else { 0 }
    }
}
