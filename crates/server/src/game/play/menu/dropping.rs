use crate::outbox::Outbox;
use calcite_data::registry;
use calcite_items::ItemStack;



use super::super::scores::Scores;
use super::super::swing::{MAIN_HAND, SwingAnimation};
use super::super::{PlayListener, SPECTATOR};
use super::acting::Drop;
use super::layout::Rule;
use super::{Acting, Outgoing, present};
use crate::game::entities::throw_movement;

const DROPPED: &str = "minecraft:dropped";
const CUSTOM: &str = "minecraft:custom";
const DROP: &str = "minecraft:drop";
const ITEMS: &str = "minecraft:item";

enum Source {
    Selected(usize),
    Carried,
    Slot { index: usize, repeat: bool },
    Creative,
    Overflow,
}

pub struct PlayerDrop {
    menu: i32,
    source: Source,
    pub stack: ItemStack,
}

impl PlayListener {
    fn request_drop(&self, stack: ItemStack, source: Source, acting: &mut Acting) {
        acting.defer(Outgoing::PlayerDrop(PlayerDrop { stack, source, menu: self.active_menu_id() }));
    }

    pub(super) fn drop_overflow(&mut self, stack: ItemStack, acting: &mut Acting) {
        if acting.shared.inventory_hooks.drop {
            self.request_drop(stack, Source::Overflow, acting);
        } else {
            self.drop_stack(stack, true, true, acting);
        }
    }

    pub(super) fn drop_stack(&mut self, stack: ItemStack, from_hand: bool, predicted: bool, acting: &mut Acting) {
        if from_hand && acting.shared.inventory_hooks.drop {
            self.request_drop(stack, Source::Creative, acting);
            return;
        }
        let (item, count) = (stack.item, stack.count);
        if let Some(drop) = self.prepare_drop(stack, from_hand, predicted, acting.commands) {
            acting.drop_item(drop);
            if from_hand {
                self.award_drop(item, count, acting.commands, acting.scores);
            }
        }
    }

    pub(in crate::game::play) fn prepare_drop(
        &mut self,
        stack: ItemStack,
        from_hand: bool,
        predicted: bool,
        commands: &Outbox,
    ) -> Option<Drop> {
        if stack.is_empty() {
            return None;
        }
        self.swing_to(commands, MAIN_HAND, SwingAnimation::DEFAULT, !predicted);
        let delta = throw_movement(self);
        Some(Drop { stack, delta, from_hand })
    }

    pub(in crate::game::play) fn award_drop(&mut self, item: u32, count: i32, commands: &Outbox, scores: &mut Scores) {
        let name = registry(ITEMS)
            .and_then(|items| items.name_of(item as usize))
            .expect("dropped items are registered");
        self.award_named_stat(DROPPED, name, count, commands, scores);
        self.award_named_stat(CUSTOM, DROP, 1, commands, scores);
    }

    pub(super) fn drop_selected(&mut self, all: bool, acting: &mut Acting) {
        if self.game_mode == SPECTATOR {
            return;
        }
        let selected = self.inventory.selected_slot() as usize;
        let Some(stack) = self.inventory.get(selected) else { return };
        let amount = if all { stack.count } else { 1 };
        if acting.shared.inventory_hooks.drop {
            self.request_drop(stack.copy_with_count(amount), Source::Selected(selected), acting);
        } else if let Some(removed) = self.take_selected(selected, amount) {
            self.drop_stack(removed, true, true, acting);
        }
        self.reset_attack_strength();
    }

    fn take_selected(&mut self, selected: usize, amount: i32) -> Option<ItemStack> {
        let removed = self.inventory.get_mut(selected)?.split(amount);
        let left = present(self.inventory.get(selected).cloned());
        self.inventory.set(selected, left);
        let current = self.inventory.get(selected).cloned();
        let menu = self.menus.active_mut();
        if let Some(index) = menu.find_inventory_slot(selected) {
            menu.force_remote(index, current.as_ref());
        }
        if self.inventory.item_by_slot(self.used_item_hand()).is_none() {
            self.stop_using_item();
        }
        Some(removed)
    }

    pub(super) fn drop_carried(&mut self, all: bool, acting: &mut Acting) {
        let Some(mut carried) = self.menus.carried().cloned() else { return };
        let dropped = carried.split(if all { carried.count } else { 1 });
        if acting.shared.inventory_hooks.drop {
            self.request_drop(dropped, Source::Carried, acting);
        } else {
            self.menus.set_carried(Some(carried));
            self.drop_stack(dropped, true, true, acting);
        }
    }

    pub(in crate::game) fn finish_player_drop(&mut self, request: PlayerDrop, allowed: bool, acting: &mut Acting) -> bool {
        let PlayerDrop { menu, source, stack } = request;
        let matches = |current: &ItemStack| current.count >= stack.count && current.same_item_same_components(&stack);
        let mut accepted = false;
        if allowed && self.active_menu_id() == menu {
            accepted = match source {
                Source::Selected(slot) if self.inventory.get(slot).is_some_and(matches) => self.take_selected(slot, stack.count).is_some(),
                Source::Carried if self.menus.carried().is_some_and(matches) => {
                    let rest = self.menus.carried().map(|s| s.copy_with_count(s.count - stack.count));
                    self.menus.set_carried(rest);
                    true
                }
                Source::Slot { index, .. } if self.menu_item(acting, index).is_some_and(matches) => {
                    self.safe_take(index, stack.count, i32::MAX, acting).is_some()
                }
                Source::Creative | Source::Overflow => true,
                _ => false,
            };
        }
        if accepted {
            self.swing_to(acting.commands, MAIN_HAND, SwingAnimation::DEFAULT, false);
            self.award_drop(stack.item, stack.count, acting.commands, acting.scores);
            if let Source::Slot { index, repeat: true } = source
                && self.menu_item(acting, index).is_some_and(|s| s.item == stack.item)
            {
                self.throw_from_slot(index, 1, acting);
            }
        } else if matches!(source, Source::Overflow) {
            self.menus.set_carried(Some(stack));
        }
        if !acting.pending_click() && acting.anvil.is_none() {
            self.resync_menu(acting.commands, acting.shared);
        }
        accepted
    }

    pub(super) fn throw_from_slot(&mut self, index: usize, button: i8, acting: &mut Acting) {
        if acting.shared.inventory_hooks.drop {
            if self.may_pickup(acting, index) && let Some(stack) = self.menu_item(acting, index) {
                let whole = button != 0 || matches!(self.rule(index), Rule::Result | Rule::Product(_) | Rule::Trade);
                let stack = stack.copy_with_count(if whole { stack.count } else { 1 });
                self.request_drop(stack, Source::Slot { index, repeat: button == 1 }, acting);
            }
            return;
        }
        let amount = if button == 0 {
            1
        } else {
            self.menu_item(acting, index).map_or(0, |stack| stack.count)
        };
        let mut taken = self.safe_take(index, amount, i32::MAX, acting);
        if let Some(stack) = taken.clone() {
            self.drop_stack(stack, true, true, acting);
        }
        if button != 1 {
            return;
        }
        while let Some(thrown) = &taken
            && self.menu_item(acting, index).is_some_and(|stack| stack.item == thrown.item)
        {
            taken = self.safe_take(index, amount, i32::MAX, acting);
            if let Some(stack) = taken.clone() {
                self.drop_stack(stack, true, true, acting);
            }
        }
    }
}
