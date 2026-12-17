use calcite_items::{EquipmentSlot, ItemStack};

use super::super::advancements::Broadcast;
use super::super::slots::equippable_in_player_slot;
use super::super::{CREATIVE, PlayListener};
use super::layout::{Place, Rule, gear_index};
use super::{Acting, item, present};
use crate::game::send;
use crate::world::brewing::{is_brewing_fuel, is_potion_input, is_reagent};
use crate::world::cooking::{is_bucket, is_fuel};

const ARMOR_MAX_STACK_SIZE: i32 = 1;
const BUCKET_MAX_STACK_SIZE: i32 = 1;
const SINGLE_ITEM_MAX_STACK_SIZE: i32 = 1;
const POTION_MAX_STACK_SIZE: i32 = 1;
const CONTAINER_MAX_STACK_SIZE: i32 = 99;
const PREVENT_ARMOR_CHANGE: &str = "minecraft:prevent_armor_change";

impl PlayListener {
    pub(super) fn rule(&self, index: usize) -> Rule {
        self.menus.active().kind.slot(index).1
    }

    pub(super) fn menu_item<'a>(&'a self, acting: &'a Acting, index: usize) -> Option<&'a ItemStack> {
        let menu = self.menus.active();
        item(menu.kind, &menu.contents, &self.holders(acting.world_level()), index)
    }

    pub(super) fn menu_item_mut<'a>(&'a mut self, acting: &'a mut Acting, index: usize) -> Option<&'a mut ItemStack> {
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        match menu.kind.slot(index).0 {
            Place::Result => menu.contents.result.as_mut(),
            Place::Plugin(slot) => menu.contents.plugin[slot].item.as_mut(),
            Place::Craft(slot) => menu.contents.craft[slot].as_mut(),
            Place::Inventory(slot) => self.inventory.get_mut(slot),
            Place::Block(pos, slot) => {
                let level = acting.world_level_mut();
                level.block_entity_changed(pos);
                level.container_items_mut(pos)?.get_mut(slot)?.as_mut()
            }
            Place::Ender(slot) => self.carried.ender_item_mut(slot),
            Place::Entity(id, slot) => acting.world_level_mut().entity_chest_mut(id)?.items.get_mut(slot)?.as_mut(),
            Place::Gear(id, slot) => acting.world_level_mut().entity_chest_mut(id)?.items.get_mut(gear_index(slot))?.as_mut(),
        }
    }

    pub(super) fn put_menu_item(&mut self, index: usize, stack: Option<ItemStack>, acting: &mut Acting) {
        if self.rule(index) == Rule::Lectern {
            return;
        }
        let stack = present(stack);
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        match menu.kind.slot(index).0 {
            Place::Result => menu.contents.result = stack,
            Place::Plugin(slot) => menu.contents.plugin[slot].item = stack,
            Place::Craft(slot) => menu.contents.craft[slot] = stack,
            Place::Inventory(slot) => self.inventory.set(slot, stack),
            Place::Block(pos, slot) => acting.world_level_mut().set_container_item(pos, slot, stack),
            Place::Ender(slot) => self.carried.set_ender_item(slot, stack),
            Place::Entity(id, slot) => {
                if let Some(target) = acting.world_level_mut().entity_chest_mut(id).and_then(|chest| chest.items.get_mut(slot)) {
                    *target = stack;
                }
            }
            Place::Gear(id, slot) => self.put_gear(id, slot, stack, acting),
        }
    }

    fn clear_emptied(&mut self, index: usize, acting: &mut Acting) {
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        match menu.kind.slot(index) {
            (Place::Block(pos, _), Rule::Lectern) => {
                acting.world_level_mut().take_book(pos);
                self.drain_menu_effects(acting);
            }
            (Place::Block(pos, slot), _) => {
                let level = acting.world_level_mut();
                if let Some(target) = level.container_items_mut(pos).and_then(|items| items.get_mut(slot)) {
                    *target = None;
                }
                level.block_entity_changed(pos);
            }
            _ => self.put_menu_item(index, None, acting),
        }
    }

    pub(super) fn set_slot_contents(&mut self, index: usize, stack: Option<ItemStack>, acting: &mut Acting) {
        self.put_menu_item(index, stack, acting);
        if self.rule(index) == Rule::Craft {
            self.grid_changed(acting);
        }
        self.slot_changed(index, acting);
    }

    pub(super) fn slot_changed(&mut self, index: usize, acting: &mut Acting) {
        match self.rule(index) {
            Rule::Input(..) => self.station_changed(acting),
            Rule::Payment | Rule::Trade => self.merchant_changed(acting),
            _ => {}
        }
    }

    pub(super) fn set_by_player(&mut self, index: usize, stack: Option<ItemStack>, acting: &mut Acting) {
        let previous = self.menu_item(acting, index).cloned();
        self.set_by_player_from(index, stack, previous.as_ref(), acting);
    }

    pub(super) fn set_by_player_from(
        &mut self,
        index: usize,
        stack: Option<ItemStack>,
        previous: Option<&ItemStack>,
        acting: &mut Acting,
    ) {
        match self.rule(index) {
            Rule::Armor(slot) => self.on_equip_item(slot, previous, stack.as_ref(), acting),
            Rule::Offhand => self.on_equip_item(EquipmentSlot::OffHand, previous, stack.as_ref(), acting),
            Rule::Gear(slot) => self.on_equip_gear(slot, previous, stack.as_ref(), acting),
            _ => {}
        }
        self.set_slot_contents(index, stack, acting);
    }

    pub(super) fn on_equip_item(
        &mut self,
        slot: EquipmentSlot,
        old: Option<&ItemStack>,
        new: Option<&ItemStack>,
        acting: &mut Acting,
    ) {
        if let Some(sound) = self.equip_changed_sound(slot, old, new) {
            send(acting.commands, sound.packet.clone());
            acting.others.push(Broadcast::Sound(sound));
        }
    }

    pub(super) fn may_place(&self, index: usize, stack: &ItemStack, acting: &Acting) -> bool {
        if let Some(slot) = self.menus.active().contents.plugin.get(index) { return slot.place; }
        match self.rule(index) {
            Rule::Result | Rule::FurnaceResult | Rule::Product(_) | Rule::Preview | Rule::Trade => false,
            Rule::CrafterGrid(slot) => self.crafter_slot_enabled(acting, slot),
            Rule::Input(station, slot) => self.station_may_place(station, slot, stack),
            Rule::Armor(slot) => equippable_in_player_slot(stack, slot),
            Rule::Gear(slot) => self.gear_may_place(slot, stack, acting),
            Rule::Shulker => stack.can_fit_inside_containers(),
            Rule::Fuel => is_fuel(stack) || is_bucket(stack),
            Rule::Potion => is_potion_input(stack),
            Rule::Reagent => is_reagent(stack),
            Rule::BrewingFuel => is_brewing_fuel(stack),
            Rule::Plain | Rule::Craft | Rule::Offhand | Rule::Payment | Rule::Lectern => true,
        }
    }

    pub(super) fn may_pickup(&self, acting: &Acting, index: usize) -> bool {
        if let Some(slot) = self.menus.active().contents.plugin.get(index) { return slot.pickup; }
        if let Rule::Product(station) = self.rule(index) {
            return self.product_may_pickup(station);
        }
        if self.rule(index) == Rule::Trade {
            return self.merchant_may_pickup(acting);
        }
        if self.rule(index) == Rule::Preview {
            return false;
        }
        if !matches!(self.rule(index), Rule::Armor(_) | Rule::Gear(_)) || self.game_mode == CREATIVE {
            return true;
        }
        !self
            .menu_item(acting, index)
            .is_some_and(|stack| stack.has_enchantment_effect(PREVENT_ARMOR_CHANGE))
    }

    pub(super) fn slot_max_stack_size(&self, index: usize, stack: &ItemStack) -> i32 {
        if let Some(slot) = self.menus.active().contents.plugin.get(index) { return slot.limit.min(stack.max_stack_size()); }
        let container = match self.rule(index) {
            Rule::Armor(_) | Rule::Gear(_) => ARMOR_MAX_STACK_SIZE,
            Rule::Fuel if is_bucket(stack) => BUCKET_MAX_STACK_SIZE,
            Rule::Potion => POTION_MAX_STACK_SIZE,
            Rule::Input(station, slot) if station.single_item_slot(slot) => SINGLE_ITEM_MAX_STACK_SIZE,
            Rule::Lectern => SINGLE_ITEM_MAX_STACK_SIZE,
            _ => CONTAINER_MAX_STACK_SIZE,
        };
        container.min(stack.max_stack_size())
    }

    pub(super) fn allow_modification(&self, acting: &Acting, index: usize) -> bool {
        self.may_pickup(acting, index)
            && match self.menu_item(acting, index) {
                Some(stack) => self.may_place(index, stack, acting),
                None => !matches!(
                    self.rule(index),
                    Rule::Result
                        | Rule::Armor(_)
                        | Rule::Gear(_)
                        | Rule::Fuel
                        | Rule::FurnaceResult
                        | Rule::Product(_)
                        | Rule::Trade
                        | Rule::Potion
                        | Rule::Reagent
                        | Rule::BrewingFuel
                ),
            }
    }

    pub(super) fn remove(&mut self, index: usize, amount: i32, acting: &mut Acting) -> Option<ItemStack> {
        if let Rule::Product(_) = self.rule(index) {
            return self.menus.active_mut().contents.result.take();
        }
        if matches!(self.rule(index), Rule::Result | Rule::Trade) {
            let contents = &mut self.menus.active_mut().contents;
            if let Some(result) = &contents.result {
                contents.remove_count += amount.min(result.count);
            }
            return contents.result.take();
        }
        if self.rule(index) == Rule::FurnaceResult
            && let Some(result) = self.menu_item(acting, index)
        {
            let removed = amount.min(result.count);
            self.menus.active_mut().contents.remove_count += removed;
        }
        if amount <= 0 {
            return None;
        }
        let taken = present(Some(self.menu_item_mut(acting, index)?.split(amount)));
        if self.menu_item(acting, index).is_some_and(ItemStack::is_empty) {
            self.clear_emptied(index, acting);
        }
        if taken.is_some() && self.rule(index) == Rule::Craft {
            self.grid_changed(acting);
        }
        if taken.is_some() {
            self.slot_changed(index, acting);
        }
        taken
    }

    pub(super) fn try_remove(&mut self, index: usize, amount: i32, max: i32, acting: &mut Acting) -> Option<ItemStack> {
        if !self.may_pickup(acting, index) {
            return None;
        }
        let count = self.menu_item(acting, index).map_or(0, |stack| stack.count);
        if !self.allow_modification(acting, index) && max < count {
            return None;
        }
        self.before_product_take(index, acting);
        let taken = self.remove(index, amount.min(max), acting)?;
        if self.menu_item(acting, index).is_none() {
            self.set_by_player_from(index, None, Some(&taken), acting);
        }
        Some(taken)
    }

    pub(super) fn safe_take(&mut self, index: usize, amount: i32, max: i32, acting: &mut Acting) -> Option<ItemStack> {
        let mut taken = self.try_remove(index, amount, max, acting)?;
        self.on_take(index, &mut taken, acting);
        Some(taken)
    }

    pub(super) fn safe_insert(
        &mut self,
        index: usize,
        mut input: ItemStack,
        amount: i32,
        acting: &mut Acting,
    ) -> Option<ItemStack> {
        if input.is_empty() || !self.may_place(index, &input, acting) {
            return present(Some(input));
        }
        let existing = self.menu_item(acting, index).cloned();
        let room = self.slot_max_stack_size(index, &input) - existing.as_ref().map_or(0, |stack| stack.count);
        let transferable = amount.min(input.count).min(room);
        if transferable <= 0 {
            return Some(input);
        }
        match existing {
            None => {
                let part = input.split(transferable);
                self.set_by_player(index, Some(part), acting);
            }
            Some(existing) if existing.same_item_same_components(&input) => {
                input.count -= transferable;
                let grown = existing.copy_with_count(existing.count + transferable);
                self.set_by_player_from(index, Some(grown.clone()), Some(&grown), acting);
            }
            Some(_) => {}
        }
        present(Some(input))
    }

    pub(super) fn on_take(&mut self, index: usize, taken: &mut ItemStack, acting: &mut Acting) {
        match self.rule(index) {
            Rule::Result => self.take_result(taken, acting),
            Rule::FurnaceResult => self.take_furnace_result(taken, acting),
            Rule::Product(station) => self.take_product(station, taken, acting),
            Rule::Potion => self.take_potion(taken, acting),
            Rule::Trade => self.take_trade(taken, acting),
            Rule::Payment => self.merchant_changed(acting),
            _ => {}
        }
    }

    pub(super) fn on_swap_craft(&mut self, index: usize, count: i32) {
        if self.rule(index) == Rule::Result {
            self.menus.active_mut().contents.remove_count += count;
        }
    }
}
