use crate::outbox::Outbox;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, ActionRequest, ItemAction};

use super::super::chatting::Followup;
use super::super::scores::Scores;
use super::super::sight::Signal;
use super::super::{CREATIVE, PlayListener, SPECTATOR};
use super::layout::Kind;
use super::stations::Station;
use super::{Acting, Menu, Outgoing, encoded};
use crate::game::{Shared, send};

const STAB_TOLERANCE: i32 = 5;

const FIRST_CREATIVE_SLOT: i16 = 1;
const LAST_CREATIVE_SLOT: i16 = 45;
const MALFORMED: &str =
    "io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:set_creative_mode_slot'";

impl PlayListener {
    pub(in super::super) fn close_container(&mut self, acting: &mut Acting) {
        self.do_close_container(acting);
    }

    pub(in crate::game) fn remove_menus(&mut self, dropping: bool, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        let open = self.menus.open.take();
        self.menu_removed(dropping, &mut acting);
        self.menus.open = open;
        if self.menus.open.is_some() {
            self.menu_removed(dropping, &mut acting);
            if let Some(open) = self.menus.open.take() {
                self.menus.inventory.transfer_state(&open);
            }
        }
        acting.finish(followups);
    }

    pub(super) fn do_close_container(&mut self, acting: &mut Acting) {
        self.menu_removed(false, acting);
        if let Some(open) = self.menus.open.take() {
            self.menus.inventory.transfer_state(&open);
        }
    }

    fn menu_removed(&mut self, dropping: bool, acting: &mut Acting) {
        let kind = self.menus.active().kind;
        let payment = match kind {
            Kind::Station { station: Station::Beacon, .. } => self.menus.active_mut().contents.craft[0].take(),
            _ => None,
        };
        for stack in self.menus.active_mut().take_leftovers() {
            if dropping {
                self.drop_stack(stack, false, false, acting);
            } else {
                self.place_back(stack, acting);
            }
        }
        if let Some(payment) = payment {
            self.drop_stack(payment, false, false, acting);
        }
        self.stop_open(kind, acting);
    }

    fn place_back(&mut self, mut stack: ItemStack, acting: &mut Acting) {
        let infinite = self.game_mode == CREATIVE;
        for slot in self.inventory.place_back(&mut stack, infinite) {
            let item = encoded(self.inventory.get(slot));
            send(acting.commands, play::set_player_inventory(slot as i32, &item));
        }
        self.drop_stack(stack, false, false, acting);
    }

    pub(in super::super) fn set_creative_slot(&mut self, slot: i16, item: &[u8], acting: &mut Acting) -> Result<(), String> {
        let stack = ItemStack::read_untrusted(item).map_err(|_| MALFORMED.to_owned())?;
        if self.game_mode != CREATIVE {
            return Ok(());
        }
        let valid = stack.as_ref().is_none_or(|stack| stack.count <= stack.max_stack_size());
        if valid && slot < 0 {
            let seconds = acting.shared.settings.play.creative_drop_spam_seconds;
            if self.menus.drop_spam.under_threshold(seconds) {
                self.menus.drop_spam.increment();
                if let Some(stack) = stack {
                    self.drop_stack(stack, true, true, acting);
                }
            } else {
                crate::log::warn(&format!(
                    "Player {} was dropping items too fast in creative mode, ignoring.",
                    self.profile.name
                ));
            }
            return Ok(());
        }
        if !valid || !(FIRST_CREATIVE_SLOT..=LAST_CREATIVE_SLOT).contains(&slot) {
            return Ok(());
        }
        let index = slot as usize;
        let open = self.menus.open.take();
        self.set_by_player(index, stack.clone(), acting);
        self.menus.inventory.force_remote(index, stack.as_ref());
        self.menus.open = open;
        self.broadcast_inventory_menu(acting);
        Ok(())
    }

    pub(in crate::game) fn swap_hands(&mut self, change: calcite_plugins::Change<(calcite_plugins::Item, calcite_plugins::Item)>, acting: &mut Acting) {
        use EquipmentSlot::{MainHand, OffHand};
        use calcite_plugins::Change;
        let (main, off) = match change {
            Change::Cancel => {
                self.send_all_inventory_data(acting.commands, acting.shared);
                if self.menus.open.is_some() { self.resync_menu(acting.commands, acting.shared); }
                return;
            }
            Change::Keep => (self.inventory.item_by_slot(OffHand).cloned(), self.inventory.item_by_slot(MainHand).cloned()),
            Change::Replace((main, off)) => (main.stack(), off.stack()),
        };
        for (slot, stack) in [(OffHand, off), (MainHand, main)] {
            let old = self.inventory.set_item_by_slot(slot, stack);
            let new = self.inventory.item_by_slot(slot).cloned();
            self.on_equip_item(slot, old.as_ref(), new.as_ref(), acting);
        }
        self.stop_using_item();
        self.broadcast_inventory_menu(acting);
        if self.menus.open.is_some() { self.broadcast_open_menu(acting); }
    }

    pub(in super::super) fn item_action(&mut self, request: &ActionRequest, now: u64, acting: &mut Acting) {
        if !self.movement.client_loaded() {
            return;
        }
        self.last_action = now;
        if matches!(request.action, ItemAction::DropItem | ItemAction::DropAllItems) {
            self.drop_selected(request.action == ItemAction::DropAllItems, acting);
        }
        if request.action == ItemAction::SwapItemWithOffhand && self.game_mode != SPECTATOR {
            if acting.shared.inventory_hooks.swap {
                acting.defer(Outgoing::SwapHands);
            } else {
                self.swap_hands(calcite_plugins::Change::Keep, acting);
            }
        }
        if request.action == ItemAction::Stab && self.game_mode != SPECTATOR {
            let weapon = self.weapon();
            if !self.cannot_attack_with(&weapon, STAB_TOLERANCE) && Self::pierces(&weapon) {
                self.signal(Signal::Stab);
            }
        }
        if request.action == ItemAction::ReleaseUseItem {
            self.release_using_item(acting);
        }
        if request.action == ItemAction::CancelUseItem {
            self.stop_using_item();
        }
    }
}

impl Menu {
    pub(super) fn take_leftovers(&mut self) -> Vec<ItemStack> {
        let contents = &mut self.contents;
        if self.kind == Kind::Inventory {
            contents.result = None;
        }
        let carried = contents.carried.take();
        carried.into_iter().chain(contents.craft.iter_mut().filter_map(Option::take)).collect()
    }
}
