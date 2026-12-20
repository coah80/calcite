use crate::outbox::Outbox;
use calcite_data::BlockState;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{BlockHit, Sound};
use calcite_random::RandomSource;


use super::PlayListener;
use super::block_item::Used;
use super::scores::Scores;
use super::wear::Wear;
use crate::game::Shared;
use crate::game::sounds::{BLOCKS, PLAYERS, sound_id};
use crate::world::blocks::{Pos, UPDATE_ALL, UPDATE_ALL_IMMEDIATE};
use crate::world::game_events::{BLOCK_CHANGE, BLOCK_PLACE, Context};
use crate::world::interaction::{block_center, can_light, with_bool};

const FLINT_SOUND: &str = "minecraft:item.flintandsteel.use";
const CHARGE_SOUND: &str = "minecraft:item.firecharge.use";
const LIT: &str = "lit";
const FLINT_PITCH: f32 = 0.8;
const FLINT_PITCH_SPREAD: f32 = 0.4;
const CHARGE_PITCH_SPREAD: f32 = 0.2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Igniter {
    FlintAndSteel,
    FireCharge,
}

impl crate::game::Game {
    pub(in crate::game) fn plugin_ignite(&mut self, id: crate::messages::ConnectionId, level: usize, igniter: Igniter, (pos, clicked): (Pos, Pos), lit: BlockState, (slot, item): (EquipmentSlot, u32)) {
        let Some(uuid) = self.player(id).map(PlayListener::uuid) else { return };
        let cause = if igniter == Igniter::FireCharge { "FIREBALL" } else { "FLINT_AND_STEEL" };
        let old = self.shared.world.levels[level].block(pos);
        if self.cancel_block_action(level, pos, calcite_plugins::world_events::BlockAction::Ignite(cause, None, Some(uuid)))
            || self.shared.world.levels[level].block(pos) != old { return; }
        let Some(peer) = self.peers.get_mut(&id) else { return };
        let crate::game::Listener::Play(player) = &mut peer.listener else { return };
        if player.level != level || player.inventory.item_by_slot(slot).is_none_or(|s| s.item != item) { return; }
        let Some(mut stack) = player.inventory.set_item_by_slot(slot, None) else { return };
        let mut others = Vec::new();
        let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
        let count = stack.count;
        player.finish_ignite(igniter, (pos, clicked), lit, (&mut stack, slot), &peer.commands, &mut self.shared, &mut scores);
        if player.has_infinite_materials() { stack.count = count; }
        player.inventory.set_item_by_slot(slot, (!stack.is_empty()).then_some(stack));
        self.broadcast_from(id, &others);
    }
}

impl PlayListener {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ignite(
        &mut self,
        igniter: Igniter,
        stack: &mut ItemStack,
        hit: BlockHit,
        slot: EquipmentSlot,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        let forward = self.looking().direction();
        let level = &mut shared.world.levels[self.level];
        let state = level.block(hit.pos);
        let (pos, lit) = if can_light(state) {
            (hit.pos, with_bool(state, LIT, true))
        } else {
            let pos = hit.direction.relative(hit.pos);
            if !level.can_place_fire(pos, forward) {
                return Used::Fail;
            }
            (pos, BlockState::AIR)
        };
        if level.plugin_events.ignite {
            self.signal(super::Signal::Ignite(igniter, pos, hit.pos, lit, slot, stack.item));
            return Used::Success { to_self: false };
        }
        self.finish_ignite(igniter, (pos, hit.pos), lit, (stack, slot), commands, shared, scores);
        Used::Success { to_self: false }
    }

    fn finish_ignite(&mut self, igniter: Igniter, (pos, clicked): (Pos, Pos), lit: BlockState, (stack, slot): (&mut ItemStack, EquipmentSlot), commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        self.ignite_at(igniter, (pos, clicked), lit, commands, shared);
        match igniter {
            Igniter::FlintAndSteel => {
                if lit.is_air() {
                    self.placed_block(pos, stack, commands, shared, scores.board);
                }
                self.hurt_and_break(stack, 1, slot, &mut Wear { shared, commands, scores });
            }
            Igniter::FireCharge => stack.count -= 1,
        }
    }

    fn ignite_at(&mut self, igniter: Igniter, (pos, clicked): (Pos, Pos), lit: BlockState, commands: &Outbox, shared: &mut Shared) {
        let source = self.vibration_source();
        if igniter == Igniter::FireCharge || !lit.is_air() {
            self.igniter_sound(igniter, pos, commands, shared);
        }
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        let placed = if lit.is_air() { level.fire_state(pos) } else { lit };
        let flags = if igniter == Igniter::FlintAndSteel { UPDATE_ALL_IMMEDIATE } else { UPDATE_ALL };
        level.set_block(pos, placed, flags);
        let (event, at) = match (lit.is_air(), igniter) {
            (false, _) => (BLOCK_CHANGE, pos),
            (true, Igniter::FlintAndSteel) => (BLOCK_PLACE, clicked),
            (true, Igniter::FireCharge) => (BLOCK_PLACE, pos),
        };
        level.block_game_event(event, at, Context::of(Some(source), None));
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        if igniter == Igniter::FlintAndSteel && lit.is_air() {
            self.igniter_sound(igniter, pos, commands, shared);
        }
    }

    pub(super) fn igniter_sound(&mut self, igniter: Igniter, pos: Pos, commands: &Outbox, shared: &mut Shared) {
        let level = &mut shared.world.levels[self.level];
        let (event, source, pitch) = match igniter {
            Igniter::FlintAndSteel => (FLINT_SOUND, PLAYERS, level.random.next_float() * FLINT_PITCH_SPREAD + FLINT_PITCH),
            Igniter::FireCharge => {
                let pitch = (level.random.next_float() - level.random.next_float()) * CHARGE_PITCH_SPREAD + 1.0;
                (CHARGE_SOUND, BLOCKS, pitch)
            }
        };
        let seed = level.sound_seeds.borrow_mut().next_long();
        let sound = Sound { source, position: block_center(pos), volume: 1.0, pitch, seed };
        self.play_sound_at(sound_id(event), &sound, false, commands);
    }
}
