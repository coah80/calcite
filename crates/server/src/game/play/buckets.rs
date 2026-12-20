use crate::outbox::Outbox;
use calcite_data::attribute_ids::BLOCK_INTERACTION_RANGE;
use calcite_data::{Bucket, BucketKind, LiquidContainer, empty_bucket};
use calcite_items::{ItemStack, Patch};
use calcite_physics::{BlockHitResult, ClipBlock, ClipContext};
use calcite_protocol::play::{self, Sound};
use calcite_random::RandomSource;


use super::PlayListener;
use super::advancements::Broadcast;
use super::body::view_vector;
use super::chatting::Followup;
use super::combat::Arena;
use super::menu::{Drop, Outgoing};
use super::scores::Scores;
use super::sight::Signal;
use super::swing::{MAIN_HAND, SwingAnimation};
use crate::game::Shared;
use crate::game::entities::throw_movement;
use crate::game::sounds::{PLAYERS, PlacedSound};
use crate::world::clip::ClipFluid;
use crate::world::fluids::{Emptying, FLUID_PICKUP, Poured, water};
use crate::world::game_events::Context;
use crate::world::interaction::FillRule;

pub enum Filled {
    Pass,
    Fail,
    Kept(ItemStack),
    Transformed(ItemStack),
}

impl PlayListener {
    pub(in crate::game) fn bucket_intent(&self, shared: &Shared, request: &play::UseItemRequest, stack: &ItemStack) -> Option<(BlockHitResult, [i32; 3], u32)> {
        let bucket = calcite_data::bucket(stack.item)?;
        if self.is_spectator() || self.is_item_on_cooldown(stack) || stack.is_empty() { return None; }
        let fill = bucket.fluid.is_empty() && matches!(bucket.kind, BucketKind::Plain);
        let fluid = if fill { ClipFluid::SourceOnly } else { ClipFluid::None };
        let rotation = [request.yaw, request.pitch].map(calcite_java::mth::wrap_degrees);
        let hit = self.clip_at(shared, self.attributes.value(BLOCK_INTERACTION_RANGE), fluid, rotation);
        let level = &shared.world.levels[self.level];
        if hit.miss || !self.may_interact(shared, hit.pos) || !self.may_place_on(stack, level, hit.pos) { return None; }
        let state = level.block(hit.pos);
        let creative = self.has_infinite_materials();
        if fill { return Some((hit, hit.pos, crate::world::Level::bucket_contents(state, creative)?)); }
        let container = state.block().liquid_container() != LiquidContainer::None && bucket.fluid == water();
        let pos = if container { hit.pos } else { hit.direction.relative(hit.pos) };
        let emptying = Emptying { fluid: bucket.fluid, shift: self.entity_data.shift_key_down(), creative, source: None, quiet: true };
        let pos = if bucket.fluid.is_empty() { pos } else { level.bucket_target(&emptying, pos, Some((hit.pos, hit.direction)))? };
        Some((hit, pos, empty_bucket()))
    }

    pub(super) fn use_bucket(
        &mut self,
        bucket: Bucket,
        replacement: Option<ItemStack>,
        stack: ItemStack,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> Filled {
        let mob = match bucket.kind {
            BucketKind::Plain => None,
            BucketKind::Mob { entity, empty_sound } => Some((entity as usize, empty_sound)),
        };
        let fluid = if bucket.fluid.is_empty() && mob.is_none() { ClipFluid::SourceOnly } else { ClipFluid::None };
        let hit = self.pov_hit(shared, fluid);
        if hit.miss {
            return Filled::Pass;
        }
        let (pos, direction) = (hit.pos, hit.direction);
        let level = &shared.world.levels[self.level];
        if !self.may_interact(shared, pos) || !self.may_place_on(&stack, level, pos) {
            return Filled::Fail;
        }
        let clicked = level.block(pos);
        let into_container = clicked.block().liquid_container() != LiquidContainer::None && bucket.fluid == water();
        let place_pos = if into_container { pos } else { direction.relative(pos) };
        let emptying = Emptying {
            fluid: bucket.fluid,
            shift: self.entity_data.shift_key_down(),
            creative: self.has_infinite_materials(),
            source: Some(self.vibration_source()),
            quiet: mob.is_some(),
        };
        let mut effects = Vec::new();
        let level = &mut shared.world.levels[self.level];
        let dry_mob = mob.is_some() && bucket.fluid.is_empty();
        let poured = if dry_mob { Some(Poured::Placed) } else { level.empty_bucket(&emptying, place_pos, Some((pos, direction)), &mut effects) };
        if let Some(poured) = poured {
            self.apply_effects(commands, effects);
            if let Some((kind, sound)) = mob {
                if poured == Poured::Placed {
                    self.play_empty_fish_sound(shared, sound, place_pos, commands);
                }
                self.release_bucket_mob(&stack, kind, place_pos, shared);
            }
            if !bucket.fluid.is_empty() {
                self.placed_block(place_pos, &stack, commands, shared, scores.board);
            }
            self.award_item_used(stack.item, commands, scores);
            let empty = if self.has_infinite_materials() {
                stack.clone()
            } else {
                ItemStack::new(empty_bucket(), 1, Patch::default())
            };
            return self.filled_result(stack, replacement.unwrap_or(empty), commands, followups);
        }
        if !bucket.fluid.is_empty() {
            return Filled::Fail;
        }
        let state = level.block(pos);
        let Some(pickup) = state.block().bucket_pickup() else {
            return Filled::Fail;
        };
        let Some(taken) = level.pickup_block(pos, state, self.has_infinite_materials()) else {
            return Filled::Fail;
        };
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.award_item_used(stack.item, commands, scores);
        if let Some(sound) = pickup.sound {
            self.announce_pickup_sound(shared, sound);
        }
        let source = Some(self.vibration_source());
        shared.world.levels[self.level].block_game_event(FLUID_PICKUP, pos, Context::of(source, None));
        let taken = replacement.unwrap_or_else(|| ItemStack::new(taken, 1, Patch::default()));
        let (filled, seen) = self.filled_result_with(stack, taken, FillRule::Limited, commands, followups);
        self.trigger(&mut Arena { commands, shared, scores }, |advancements, rewards| advancements.filled_bucket(&seen, rewards));
        filled
    }

    pub(in crate::game::play) fn pov_hit(&self, shared: &Shared, fluid: ClipFluid) -> BlockHitResult {
        self.clip_view(shared, self.attributes.value(BLOCK_INTERACTION_RANGE), fluid)
    }

    pub fn pick(&self, shared: &Shared, distance: f64) -> BlockHitResult {
        self.clip_view(shared, distance, ClipFluid::None)
    }

    fn clip_view(&self, shared: &Shared, distance: f64, fluid: ClipFluid) -> BlockHitResult {
        self.clip_at(shared, distance, fluid, self.rotation())
    }

    fn clip_at(&self, shared: &Shared, distance: f64, fluid: ClipFluid, [y_rot, x_rot]: [f32; 2]) -> BlockHitResult {
        let from = self.eye_position(shared, true);
        let view = view_vector(x_rot, y_rot);
        let to = std::array::from_fn(|axis| from[axis] + view[axis] * distance);
        let collision = self.collision_context();
        let context = ClipContext { from, to, block: ClipBlock::Outline, fluid, collision: &collision };
        calcite_physics::clip(&shared.world.levels[self.level], &context)
    }

    pub(in crate::game::play) fn filled_result(&mut self, stack: ItemStack, filled: ItemStack, commands: &Outbox, followups: &mut Vec<Followup>) -> Filled {
        self.filled_result_with(stack, filled, FillRule::Limited, commands, followups).0
    }

    pub(in crate::game::play) fn filled_result_with(
        &mut self,
        mut stack: ItemStack,
        filled: ItemStack,
        rule: FillRule,
        commands: &Outbox,
        followups: &mut Vec<Followup>,
    ) -> (Filled, ItemStack) {
        let mut filled = filled;
        if rule == FillRule::Limited && self.has_infinite_materials() {
            if !self.inventory.contains(&filled) {
                self.add_item(&mut filled);
            }
            return (Filled::Kept(stack), filled);
        }
        if rule == FillRule::Shrinking || !self.has_infinite_materials() {
            stack.count -= 1;
        }
        if stack.is_empty() {
            let seen = filled.clone();
            return (Filled::Transformed(filled), seen);
        }
        let added = self.add_item(&mut filled);
        let seen = filled.clone();
        if !added {
            self.swing_to(commands, MAIN_HAND, SwingAnimation::DEFAULT, false);
            let delta = throw_movement(self);
            followups.push(Followup::Replay(vec![Outgoing::Drop(Drop {
                stack: filled,
                delta,
                from_hand: false,
            })]));
        }
        (Filled::Kept(stack), seen)
    }

    fn announce_pickup_sound(&mut self, shared: &Shared, event: u32) {
        let position = self.position();
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let sound = Sound {
            source: PLAYERS,
            position,
            volume: 1.0,
            pitch: 1.0,
            seed,
        };
        let packet = play::sound(event as i32, &sound);
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range: None,
            level: self.level,
            position,
            volume: 1.0,
            packet,
        })));
    }
}
