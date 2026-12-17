use calcite_items::{EquipmentSlot, ItemStack};

use super::super::PlayListener;
use super::super::slots::equipment_slot_for;
use super::furnace::furnace_moves;
use super::{Acting, Station};
use super::layout::{Rule, 
    ARMOR_END, ARMOR_START, CRAFT_START, HOTBAR_END, HOTBAR_START, Kind, MAIN_END, MAIN_START, OFFHAND_SLOT, RESULT_SLOT,
};

const LAST_ARMOR_SLOT: usize = 8;
const CRAFTING_GRID_END: usize = 10;
const CRAFTING_HOTBAR_START: usize = 37;
const CRAFTING_END: usize = 46;

fn armor_index(slot: EquipmentSlot) -> Option<usize> {
    match slot {
        EquipmentSlot::Feet => Some(0),
        EquipmentSlot::Legs => Some(1),
        EquipmentSlot::Chest => Some(2),
        EquipmentSlot::Head => Some(3),
        _ => None,
    }
}

impl PlayListener {
    pub(super) fn quick_move_stack(&mut self, index: usize, acting: &mut Acting) -> Option<ItemStack> {
        match self.menus.active().kind {
            Kind::Brewing(_) => return self.quick_move_brewing(index, acting),
            Kind::Mount { .. } => return self.quick_move_mount(index, acting),
            Kind::Merchant(_) => return self.quick_move_merchant(index, acting),
            _ => {}
        }
        self.before_product_take(index, acting);
        let clicked = self.menu_item(acting, index)?.clone();
        let mut stack = clicked.clone();
        let kind = self.menus.active().kind;
        if index == RESULT_SLOT && matches!(kind, Kind::Crafting(_)) {
            self.craft_in_slot(index, &mut stack, acting);
        }
        let ranges = self.quick_move_ranges(kind, index, &clicked, acting);
        if !ranges
            .into_iter()
            .any(|(start, end, backwards)| self.move_item_stack_to(&mut stack, start, end, backwards, acting))
        {
            return None;
        }
        if !stack.is_empty()
            && let Some(source) = self.menu_item_mut(acting, index)
        {
            source.count = stack.count;
            self.slot_changed(index, acting);
        }
        let crafted = index == RESULT_SLOT && kind.crafts();
        let count = clicked.count - stack.count;
        if count > 0 {
            match self.rule(index) {
                Rule::Result if crafted => self.quick_crafted(&clicked, count, acting),
                Rule::FurnaceResult => self.furnace_quick_crafted(&clicked, count, acting),
                _ => {}
            }
        }
        if stack.is_empty() {
            self.set_by_player_from(index, None, Some(&clicked), acting);
        }
        if matches!(kind, Kind::Chest { .. } | Kind::ShulkerBox(_) | Kind::Hopper(_) | Kind::HopperCart(_)) {
            return Some(clicked);
        }
        if stack.count == clicked.count {
            return None;
        }
        self.on_take(index, &mut stack, acting);
        if matches!(kind, Kind::Station { station: Station::Cartography, .. }) {
            self.broadcast_open_menu(acting);
        }
        if crafted || self.rule(index) == Rule::Product(Station::Stonecutter) {
            self.drop_stack(stack, false, true, acting);
        }
        Some(clicked)
    }

    fn quick_move_ranges(&self, kind: Kind, index: usize, clicked: &ItemStack, acting: &Acting) -> Vec<(usize, usize, bool)> {
        let size = kind.container_size();
        let all = kind.slot_count();
        match kind {
            Kind::Inventory => vec![self.inventory_move(index, clicked, acting)],
            Kind::Crafting(_) => match index {
                RESULT_SLOT => vec![(CRAFTING_GRID_END, CRAFTING_END, true)],
                CRAFTING_GRID_END..CRAFTING_HOTBAR_START => {
                    vec![(CRAFT_START, CRAFTING_GRID_END, false), (CRAFTING_HOTBAR_START, CRAFTING_END, false)]
                }
                CRAFTING_HOTBAR_START..CRAFTING_END => {
                    vec![(CRAFT_START, CRAFTING_GRID_END, false), (CRAFTING_GRID_END, CRAFTING_HOTBAR_START, false)]
                }
                _ => vec![(CRAFTING_GRID_END, CRAFTING_END, false)],
            },
            Kind::Furnace { cooking, .. } => vec![furnace_moves(cooking, index, clicked)],
            Kind::Station { station, .. } => self.station_moves(station, index, clicked).into_iter().collect(),
            Kind::Lectern(_) => Vec::new(),
            Kind::Crafter(_) => vec![super::crafter::crafter_moves(index)],
            _ if index < size => vec![(size, all, true)],
            _ => vec![(0, size, false)],
        }
    }

    fn inventory_move(&self, index: usize, clicked: &ItemStack, acting: &Acting) -> (usize, usize, bool) {
        let equipment = equipment_slot_for(clicked);
        let armor = armor_index(equipment).map(|armor| LAST_ARMOR_SLOT - armor);
        match index {
            RESULT_SLOT => (MAIN_START, OFFHAND_SLOT, true),
            CRAFT_START..ARMOR_START | ARMOR_START..ARMOR_END => (MAIN_START, OFFHAND_SLOT, false),
            _ if armor.is_some_and(|slot| self.menu_item(acting, slot).is_none()) => {
                let slot = armor.expect("checked above");
                (slot, slot + 1, false)
            }
            _ if equipment == EquipmentSlot::OffHand && self.menu_item(acting, OFFHAND_SLOT).is_none() => {
                (OFFHAND_SLOT, OFFHAND_SLOT + 1, false)
            }
            MAIN_START..MAIN_END => (HOTBAR_START, HOTBAR_END, false),
            HOTBAR_START..HOTBAR_END => (MAIN_START, MAIN_END, false),
            _ => (MAIN_START, OFFHAND_SLOT, false),
        }
    }

    pub(super) fn move_item_stack_to(
        &mut self,
        stack: &mut ItemStack,
        start: usize,
        end: usize,
        backwards: bool,
        acting: &mut Acting,
    ) -> bool {
        let order: Vec<usize> = if backwards {
            (start..end).rev().collect()
        } else {
            (start..end).collect()
        };
        let mut changed = false;
        if stack.is_stackable() {
            for &destination in &order {
                if stack.is_empty() {
                    break;
                }
                let Some(target) = self.menu_item(acting, destination) else {
                    continue;
                };
                if self.menus.active().contents.plugin.get(destination).is_some_and(|slot| !slot.place)
                    || !target.same_item_same_components(stack) {
                    continue;
                }
                let max = self.slot_max_stack_size(destination, target);
                let total = target.count + stack.count;
                let merged = if total <= max {
                    stack.count = 0;
                    total
                } else if target.count < max {
                    stack.count -= max - target.count;
                    max
                } else {
                    continue;
                };
                if let Some(target) = self.menu_item_mut(acting, destination) {
                    target.count = merged;
                }
                self.slot_changed(destination, acting);
                changed = true;
            }
        }
        if stack.is_empty() {
            return changed;
        }
        for &destination in &order {
            if self.menu_item(acting, destination).is_none() && self.may_place(destination, stack, acting) {
                let max = self.slot_max_stack_size(destination, stack);
                let part = stack.split(stack.count.min(max));
                self.set_by_player(destination, Some(part), acting);
                return true;
            }
        }
        changed
    }
}
