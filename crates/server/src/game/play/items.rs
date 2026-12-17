use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::LegacyRandom;

use super::{CREATIVE, PlayListener};

impl PlayListener {
    pub fn random(&mut self) -> &mut LegacyRandom {
        &mut self.random
    }

    pub fn has_infinite_materials(&self) -> bool {
        self.game_mode == CREATIVE
    }

    pub fn add_item(&mut self, stack: &mut ItemStack) -> bool {
        self.insert_item(stack, self.has_infinite_materials())
    }

    pub(in crate::game) fn insert_item(&mut self, stack: &mut ItemStack, infinite: bool) -> bool {
        self.inventory.add(stack, infinite)
    }

    pub fn equipped(&self, slot: EquipmentSlot) -> Option<&ItemStack> {
        self.inventory.item_by_slot(slot)
    }

    pub fn main_hand_mut(&mut self) -> Option<&mut ItemStack> {
        self.inventory.main_hand_mut().filter(|stack| !stack.is_empty())
    }
}
