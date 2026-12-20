use crate::outbox::Outbox;
use calcite_data::{ItemUseOnRule, empty_bucket, item_interaction};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_protocol::play::BlockHit;


use super::PlayListener;
use super::block_item::{Placed, Used};
use super::igniting::Igniter;
use super::item_use::Held;
use super::placing::Nearby;
use super::scores::Scores;
use crate::game::Shared;
use crate::physics::Aabb;
use crate::world::blocks::Pos;


impl PlayListener {
    pub(super) fn use_held_on(
        &mut self,
        hit: BlockHit,
        slot: EquipmentSlot,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        let Some(mut stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
            return Used::Pass;
        };
        if self.item_use.is_on_cooldown(&stack) {
            return Used::Pass;
        }
        let count = stack.count;
        let used_stack = stack.clone();
        let used = self.use_stack_on(&mut stack, hit, slot, nearby, commands, shared, scores);
        if self.has_infinite_materials() {
            stack.count = count;
        }
        if used.consumes() || stack.count != count {
            self.inventory.set_item_by_slot(slot, Some(stack));
        }
        if used.consumes() {
            self.item_used_on_block(hit.pos, &used_stack, commands, shared, scores.board);
        }
        used
    }

    #[allow(clippy::too_many_arguments)]
    fn use_stack_on(
        &mut self,
        stack: &mut ItemStack,
        hit: BlockHit,
        slot: EquipmentSlot,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        if !self.may_place_on(stack, &shared.world.levels[self.level], hit.pos) {
            return Used::Pass;
        }
        let before = stack.clone();
        let used = match item_interaction(stack.item).use_on {
            ItemUseOnRule::Block => self.use_block_item_on(stack, hit, (slot, nearby.players,&mut nearby.placement), commands, shared, scores),
            ItemUseOnRule::Plain => self.transform_with(stack, hit, (slot, nearby.players), commands, shared, scores),
            ItemUseOnRule::Honeycomb => self.wax_block(stack, hit, commands, shared, scores.board),
            ItemUseOnRule::FlintAndSteel => self.ignite(Igniter::FlintAndSteel, stack, hit, slot, commands, shared, scores),
            ItemUseOnRule::FireCharge => self.ignite(Igniter::FireCharge, stack, hit, slot, commands, shared, scores),
            ItemUseOnRule::Shears => match self.shear_plant(stack, hit, slot, commands, shared, scores) {
                Some(used) => used,
                None => self.transform_with(stack, hit, (slot, nearby.players), commands, shared, scores),
            },
            ItemUseOnRule::EnderEye => self.place_eye(stack, hit.pos, commands, shared),
            ItemUseOnRule::BoneMeal => self.use_bone_meal(stack, hit, commands, shared),
            ItemUseOnRule::Lead => self.bind_leashes(hit.pos, &mut nearby.leash, shared),
            ItemUseOnRule::Rocket => self.launch_rocket(stack, hit, commands, shared),
            ItemUseOnRule::Map => match self.toggle_map_banner(stack, hit.pos, shared) {
                Some(used) => used,
                None => self.transform_with(stack, hit, (slot, nearby.players), commands, shared, scores),
            },
            ItemUseOnRule::Hanging => self.place_hanging(stack, hit, &mut nearby.placing, shared),
            ItemUseOnRule::ArmorStand | ItemUseOnRule::EndCrystal | ItemUseOnRule::Minecart | ItemUseOnRule::Cushion => self.place_planned(stack, &mut nearby.placing, shared),
            ItemUseOnRule::Compass => match self.lock_compass(stack, hit.pos, commands, shared) {
                Some(used) => used,
                None => self.transform_with(stack, hit, (slot, nearby.players), commands, shared, scores),
            },
            ItemUseOnRule::SolidBucket => {
                let used = self.use_block_item_on(stack, hit, (slot, nearby.players,&mut nearby.placement), commands, shared, scores);
                if used.consumes() && !self.has_infinite_materials() {
                    *stack = ItemStack::new(empty_bucket(), 1, Patch::default());
                }
                used
            }
            ItemUseOnRule::Potion => self.pour_bottle(stack, hit, commands, shared),
            ItemUseOnRule::DebugStick if self.debug_stick(stack, hit.pos, true, commands, shared) => Used::Success { to_self: false },
            ItemUseOnRule::DebugStick => Used::Fail,
            ItemUseOnRule::SpawnEgg => self.hatch_on_block(stack, hit, &mut nearby.placing, (commands, shared)),
            ItemUseOnRule::Brush => self.start_brushing(stack, slot, shared),
            ItemUseOnRule::Pass => Used::Pass,
        };
        if matches!(used, Used::Consume) && shared.inventory_hooks.consume && stack.consumable().is_some() {
            return used;
        }
        if used.consumes() {
            if item_interaction(before.item).use_on == ItemUseOnRule::SpawnEgg {
                self.signal(super::sight::Signal::UsedAfterSpawn(before.item));
            } else {
                self.award_item_used(before.item, commands, scores);
            }
            if let Held::To(remainder) = self.after_use(Held::Same, stack, &before, commands) {
                *stack = remainder;
            }
        }
        used
    }

    pub(super) fn use_block_item_on(
        &mut self,
        stack: &mut ItemStack,
        hit: BlockHit,
        (slot, obstacles,stage): (EquipmentSlot, &[Aabb],&mut super::PlacementStage),
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        match self.place_block_item(stack, (hit,stage), obstacles, commands, shared, scores.board) {
            Placed::Deferred=>Used::Fail,
            Placed::Done => Used::Success { to_self: false },
            Placed::Unported => Used::Fail,
            Placed::Failed => match self.transform_with(stack, hit, (slot, obstacles), commands, shared, scores) {
                used if used.consumes() => used,
                _ if stack.consumable().is_some() => self.consume_instead_of_placing(stack, slot, (commands, shared, scores)),
                _ => Used::Fail,
            },
        }
    }

    fn place_eye(&mut self, stack: &mut ItemStack, pos: Pos, commands: &Outbox, shared: &mut Shared) -> Used {
        let mut effects = Vec::new();
        if !shared.world.levels[self.level].place_eye(pos, &mut effects) {
            return Used::Pass;
        }
        self.apply_effects(commands, effects);
        stack.count -= 1;
        Used::Success { to_self: false }
    }
}
