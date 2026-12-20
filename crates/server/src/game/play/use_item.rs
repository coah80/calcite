use crate::outbox::Outbox;
use calcite_data::item_interaction;
use calcite_items::ItemStack;
use calcite_java::mth::wrap_degrees;
use calcite_protocol::play::{self, UseItemRequest};


use super::PlayListener;
use super::advancements::Broadcast;
use super::chatting::Followup;
use super::item_use::{Swing, UseOrigin, UseResult};
use super::placing::{hand_slot, interact_animation};
use super::scores::Scores;
use super::item_use::UseAround;
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send};
use crate::world::blocks::Pos;

const REACH_BUFFER: f64 = 1.0;
const MAIN_SLOTS: usize = 36;
const HOTBAR_SLOTS: usize = 9;

impl PlayListener {
    #[allow(clippy::too_many_arguments)]
    pub fn handle_use_item(
        &mut self,
        request: &UseItemRequest,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        announcements: &mut Vec<Broadcast>,
        followups: &mut Vec<Followup>,
        around: UseAround,
    ) {
        self.last_action = now;
        let slot = hand_slot(request.hand);
        let Some(stack) = self
            .inventory
            .item_by_slot(slot)
            .filter(|stack| !stack.is_empty() && item_interaction(stack.item).enabled)
        else {
            return;
        };
        let animation = interact_animation(Some(stack));
        let target = [wrap_degrees(request.yaw), wrap_degrees(request.pitch)];
        let [yaw, pitch] = self.movement.body.rotation;
        if target[1] != pitch || target[0] != yaw {
            self.movement.body.snap_rotation(target);
        }
        if self.demo_refuses(commands) {
            return;
        }
        let mut origin = UseOrigin {
            commands,
            shared,
            scores,
            announcements,
            followups,
            steered: around.steered,
            pickables: &around.room.pickables,
            blockers: &around.room.blockers,
            dragon_breath: around.room.dragon_breath,
            book: around.book,
            bucket_result: around.bucket_result,
        };
        if let UseResult::Success { swing, .. } = self.use_item_in_hand(slot, &mut origin)
            && swing != Swing::None
        {
            self.swing_with(commands, request.hand, animation, swing == Swing::Server);
        }
    }

    pub fn pick_block(
        &mut self,
        (pos, include_data): (Pos, bool),
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        if !self.within_block_reach(shared, pos, REACH_BUFFER) {
            return;
        }
        let level = &shared.world.levels[self.level];
        if !level.is_in_valid_bounds(pos) || !level.has_chunk_at(pos) {
            return;
        }
        let include_data = include_data && self.has_infinite_materials();
        let mut picked = level.clone_item_stack(pos, level.block(pos), include_data);
        if picked.is_empty() {
            return;
        }
        if include_data
            && let Some(entity) = level.block_entity(pos)
        {
            entity.copy_onto_picked(&mut picked);
        }
        self.try_pick_item(picked, commands, shared, board, announcements);
    }

    pub fn try_pick_item(
        &mut self,
        picked: ItemStack,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        if !item_interaction(picked.item).enabled {
            return;
        }
        let found = (0..MAIN_SLOTS).find(|slot| {
            self.inventory
                .get(*slot)
                .is_some_and(|stack| !stack.is_empty() && stack.same_item_same_components(&picked))
        });
        match found {
            Some(slot) if slot < HOTBAR_SLOTS => {
                self.inventory.select(slot as i16);
            }
            Some(slot) => self.pick_slot(slot),
            None if self.has_infinite_materials() => self.add_and_pick(picked),
            None => {}
        }
        send(commands, play::set_held_slot(self.inventory.selected_slot()));
        self.broadcast_inventory(commands, shared, board, announcements);
    }

    fn suitable_hotbar_slot(&self) -> usize {
        let selected = self.inventory.selected_slot() as usize;
        let hotbar = || (0..HOTBAR_SLOTS).map(|offset| (selected + offset) % HOTBAR_SLOTS);
        let empty = |slot: usize| self.inventory.get(slot).is_none_or(ItemStack::is_empty);
        hotbar()
            .find(|slot| empty(*slot))
            .or_else(|| hotbar().find(|slot| self.inventory.get(*slot).is_none_or(|stack| !stack.is_enchanted())))
            .unwrap_or(selected)
    }

    fn pick_slot(&mut self, slot: usize) {
        let target = self.suitable_hotbar_slot();
        self.inventory.select(target as i16);
        let held = self.inventory.get(target).cloned();
        let picked = self.inventory.get(slot).cloned();
        self.inventory.set(target, picked);
        self.inventory.set(slot, held);
    }

    fn add_and_pick(&mut self, picked: ItemStack) {
        let target = self.suitable_hotbar_slot();
        self.inventory.select(target as i16);
        if let Some(held) = self.inventory.get(target).filter(|stack| !stack.is_empty()).cloned()
            && let Some(free) = (0..MAIN_SLOTS).find(|slot| self.inventory.get(*slot).is_none_or(ItemStack::is_empty))
        {
            self.inventory.set(free, Some(held));
        }
        self.inventory.set(target, Some(picked));
    }
}
