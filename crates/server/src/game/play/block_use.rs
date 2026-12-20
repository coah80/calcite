use crate::outbox::Outbox;
use calcite_data::game_rule_ids::TNT_EXPLODES;
use crate::world::game_events::Context;
use crate::world::tnt::PRIME_FUSE;
use calcite_data::{Block, BlockState, UseItemRule, entity_type_id};
use calcite_loot::loot_table;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, BlockHit, Sound};
use calcite_random::RandomSource;


use super::PlayListener;
use super::breaking::item_name;
use super::chat::{compound, text};
use super::igniting::Igniter;
use super::scores::Scores;
use super::transforming::InteractDrop;
use super::wear::Wear;
use crate::game::block_drops::{interact_loot, item_entity};
use crate::game::entities::{create_entity, prime};
use crate::game::sounds::sound_id;
use crate::game::{Shared, send};
use crate::world::blocks::{Pos, UPDATE_ALL_IMMEDIATE};
use crate::world::interaction::{BlockUse, Outcome, SOUND_SOURCE_BLOCKS, with};

const FLINT_AND_STEEL: &str = "minecraft:flint_and_steel";
const FIRE_CHARGE: &str = "minecraft:fire_charge";
const SHEARS: &str = "minecraft:shears";
const SHEAR: &str = "minecraft:shear";
const TNT_ENTITY: &str = "minecraft:tnt";
const TNT_PRIMED: &str = "minecraft:entity.tnt.primed";
const TNT_DISABLED: &str = "block.minecraft.tnt.disabled";
const PUMPKIN_CARVE: &str = "minecraft:block.pumpkin.carve";
const CARVE_PUMPKIN: &str = "minecraft:carve/pumpkin";
const CARVED_PUMPKIN: &str = "minecraft:carved_pumpkin";
const FACING: &str = "facing";
const SEED_OFFSET: f64 = 0.65;
const SEED_HEIGHT: f64 = 0.1;
const SEED_PUSH: f64 = 0.05;
const SEED_SPREAD: f64 = 0.02;

fn holds(stack: Option<&ItemStack>, names: &[&str]) -> bool {
    stack.is_some_and(|stack| names.contains(&item_name(stack.item)))
}

impl PlayListener {
    pub(super) fn use_item_on_block(
        &mut self,
        state: BlockState,
        hit: BlockHit,
        slot: EquipmentSlot,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> BlockUse {
        let held = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned();
        match (state.block().use_item_rule(), held) {
            (UseItemRule::Tnt, Some(mut stack)) if holds(Some(&stack), &[FLINT_AND_STEEL, FIRE_CHARGE]) => {
                self.light_tnt(&mut stack, hit.pos, slot, commands, shared, scores)
            }
            (UseItemRule::Pumpkin, Some(mut stack)) if holds(Some(&stack), &[SHEARS]) => {
                self.carve_pumpkin(&mut stack, state, hit, slot, commands, shared, scores);
                BlockUse::Used(Outcome::default())
            }
            (UseItemRule::Lectern, held) => self.use_on_lectern(state, hit.pos, slot, held, commands, shared),
            (UseItemRule::Shelf, _) => self.use_on_shelf(state, hit, slot, commands, shared),
            (UseItemRule::Vault, Some(stack)) => self.use_on_vault(state, hit.pos, slot, stack, commands, shared, scores),
            _ => BlockUse::TryEmptyHand,
        }
    }

    fn light_tnt(
        &mut self,
        stack: &mut ItemStack,
        pos: Pos,
        slot: EquipmentSlot,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> BlockUse {
        if !shared.world.rules.boolean(TNT_EXPLODES) {
            let message = compound(vec![("translate", text(TNT_DISABLED))]);
            send(commands, play::system_chat(&message, true));
            return BlockUse::Pass;
        }
        if !self.may_break_with(stack, &shared.world.levels[self.level], pos) {
            return BlockUse::Used(Outcome::default());
        }
        if shared.world.levels[self.level].plugin_events.smp.prime {
            let held = stack.clone();
            self.smp_action(move |game, id, level| game.prime_by_player(id, level, pos, slot, held));
            return BlockUse::Used(Outcome::default());
        }
        self.finish_tnt(stack, pos, slot, commands, shared, scores)
    }

    pub(in crate::game) fn finish_tnt(&mut self, stack: &mut ItemStack, pos: Pos, slot: EquipmentSlot, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> BlockUse {
        self.prime_tnt(pos, commands, shared);
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        level.set_block(pos, BlockState::AIR, UPDATE_ALL_IMMEDIATE);
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        let item = stack.item;
        let igniter = if item_name(item) == FLINT_AND_STEEL { Igniter::FlintAndSteel } else { Igniter::FireCharge };
        self.igniter_sound(igniter, pos, commands, shared);
        if igniter == Igniter::FlintAndSteel {
            self.hurt_and_break(stack, 1, slot, &mut Wear { shared, commands, scores });
        } else {
            stack.consume(1, self.has_infinite_materials());
        }
        self.inventory.set_item_by_slot(slot, Some(stack.clone()));
        self.award_item_used(item, commands, scores);
        BlockUse::Used(Outcome::default())
    }

    fn prime_tnt(&mut self, pos: Pos, commands: &Outbox, shared: &mut Shared) {
        let kind = entity_type_id(TNT_ENTITY).expect("vanilla has primed TNT");
        let Some(mut tnt) = create_entity(kind, shared.next_entity_id()) else {
            return;
        };
        let level = &mut shared.world.levels[self.level];
        let primed = level.primed_at(pos, Some(self.profile.id));
        let position = primed.position;
        prime(&mut tnt, &primed);
        let seed = level.sound_seeds.borrow_mut().next_long();
        self.spawn_dropped(tnt, commands);
        let sound = Sound {
            source: SOUND_SOURCE_BLOCKS,
            position,
            volume: 1.0,
            pitch: 1.0,
            seed,
        };
        self.play_sound_at(sound_id(TNT_PRIMED), &sound, false, commands);
        let context = Context::of(Some(self.vibration_source()), None);
        shared.world.levels[self.level].block_game_event(PRIME_FUSE, pos, context);
    }

    #[allow(clippy::too_many_arguments)]
    fn carve_pumpkin(
        &mut self,
        stack: &mut ItemStack,
        state: BlockState,
        hit: BlockHit,
        slot: EquipmentSlot,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) {
        let pos = hit.pos;
        let direction = if hit.direction.is_horizontal() { hit.direction } else { self.looking().direction().opposite() };
        let table = loot_table(CARVE_PUMPKIN).expect("vanilla has the pumpkin carving table");
        let user = self.loot_user(shared);
        let drop = InteractDrop { table, state, pos, face: None, tool: stack.clone(), user };
        let [step_x, _, step_z] = direction.offset().map(f64::from);
        for seeds in interact_loot(shared, self.level, &drop) {
            let position = [
                f64::from(pos[0]) + 0.5 + step_x * SEED_OFFSET,
                f64::from(pos[1]) + SEED_HEIGHT,
                f64::from(pos[2]) + 0.5 + step_z * SEED_OFFSET,
            ];
            let Some(mut entity) = item_entity(shared, position, None, seeds, 0) else {
                continue;
            };
            let random = &mut shared.world.levels[self.level].random;
            let push_x = SEED_PUSH * step_x + random.next_double() * SEED_SPREAD;
            let push_z = SEED_PUSH * step_z + random.next_double() * SEED_SPREAD;
            entity.body.delta = [push_x, SEED_PUSH, push_z];
            self.spawn_dropped(entity, commands);
        }
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        level.play_sound(sound_id(PUMPKIN_CARVE), pos, 1.0, 1.0);
        let carved = Block::from_name(CARVED_PUMPKIN).expect("vanilla has carved pumpkins").default_state();
        level.set_block(pos, with(carved, FACING, direction.name()), UPDATE_ALL_IMMEDIATE);
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.hurt_and_break(stack, 1, slot, &mut Wear { shared, commands, scores });
        self.inventory.set_item_by_slot(slot, Some(stack.clone()));
        let context = Context::of(Some(self.vibration_source()), None);
        shared.world.levels[self.level].block_game_event(SHEAR, pos, context);
        self.award_item_used(crate::world::blocks::item_named(SHEARS), commands, scores);
    }
}
