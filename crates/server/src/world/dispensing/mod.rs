mod behaviors;
mod finishing;
mod fluids;
mod igniting;
mod placing;
mod remainder;
mod tools;
mod wither_skull;

use std::borrow::Cow;

use super::game_events::Context;
use calcite_data::{BlockState, DispenseBehavior, Direction, dispense_behaviors, entry_id};
use calcite_items::{DispenseHolder, ItemStack};
use calcite_random::RandomSource;

use super::Level;
use super::block_entities::{Data, type_name};
use super::blocks::Pos;
use super::interaction::{Effect, facing};

const DROPPER: &str = "minecraft:dropper";
const DISPENSE_BEHAVIOR_REGISTRY: &str = "minecraft:dispense_behavior";
const DISPENSE_FAILED: i32 = 1001;
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const DISPENSED: i32 = 1000;
const DISPENSE_SMOKE: i32 = 2000;
const REACH: f64 = 0.7;
const CENTER: f64 = 0.5;
const VERTICAL_DROP: f64 = 0.125;
const HORIZONTAL_DROP: f64 = 0.156_25;
const SPEED_BASE: f64 = 0.2;
const SPEED_SPREAD: f64 = 0.1;
const LIFT: f64 = 0.2;
const ACCURACY: f64 = 6.0;
const DEVIATION: f64 = 0.017_227_5;

pub enum Outcome {
    Success,
    Replaced(ItemStack),
    Failure,
    Stopped,
}

#[derive(Clone, Copy)]
pub struct Source {
    pub pos: Pos,
    pub facing: Direction,
    pub slot: usize,
}

impl Source {
    pub fn target(self) -> Pos {
        self.facing.relative(self.pos)
    }

    pub fn center(self) -> [f64; 3] {
        self.pos.map(|axis| f64::from(axis) + CENTER)
    }

    pub fn toward_facing(self, distance: f64) -> [f64; 3] {
        let step = self.facing.offset().map(f64::from);
        let center = self.center();
        std::array::from_fn(|axis| center[axis] + distance * step[axis])
    }
}

pub use fluids::{Pouring, pouring};

pub struct DispenseRequest {
    pub source: Source,
    pub stack: ItemStack,
    pub behaviors: Cow<'static, [DispenseBehavior]>,
}

pub(crate) fn behaviors_of(stack: &ItemStack, dropper: bool) -> Cow<'static, [DispenseBehavior]> {
    if dropper {
        let id = entry_id(DISPENSE_BEHAVIOR_REGISTRY, DROPPER).expect("the dropper's dispense behavior is a required registry entry");
        return Cow::Borrowed(dispense_behaviors(id));
    }
    if !placing::item_enabled(stack) {
        return Cow::Borrowed(&[DispenseBehavior::DropItem]);
    }
    item_dispense_behaviors(stack)
}

pub fn item_dispense_behaviors(stack: &ItemStack) -> Cow<'static, [DispenseBehavior]> {
    match stack.dispense_behavior() {
        Some(DispenseHolder::Registered(id)) => Cow::Borrowed(dispense_behaviors(id)),
        Some(DispenseHolder::Inline(tag)) => Cow::Owned(calcite_registries::parse_dispense_behaviors(&tag)),
        None => Cow::Borrowed(&[]),
    }
}

impl Level {
    pub(in crate::world) fn dispense(&mut self, state: BlockState, pos: Pos) {
        let Some(entity) = self.block_entity(pos) else {
            return;
        };
        if !matches!(entity.data, Data::Container(_)) {
            return;
        }
        self.unpack_loot(pos, None);
        let Some(entity) = self.block_entity(pos) else {
            return;
        };
        let dropper = type_name(entity.kind) == DROPPER;
        let Data::Container(container) = &entity.data else {
            return;
        };
        let items = container.items.clone();
        let Some(slot) = self.random_slot(&items) else {
            self.level_event(DISPENSE_FAILED, pos, 0);
            self.block_game_event(BLOCK_ACTIVATE, pos, Context::of(None, Some(state)));
            return;
        };
        let Some(stack) = items[slot].clone() else {
            return;
        };
        let Some(facing) = facing(state) else {
            return;
        };
        let behaviors = behaviors_of(&stack, dropper);
        let source = Source { pos, facing, slot };
        self.queue_effect(Effect::Dispense(Box::new(DispenseRequest { source, stack, behaviors })));
    }

    pub fn store_dispensed(&mut self, source: Source, remaining: ItemStack) {
        if let Some(item) = self
            .block_entity_mut(source.pos)
            .and_then(|entity| entity.container_mut())
            .and_then(|container| container.items.get_mut(source.slot))
        {
            *item = (!remaining.is_empty()).then_some(remaining);
        }
        self.block_entity_changed(source.pos);
    }

    fn random_slot(&mut self, items: &[Option<ItemStack>]) -> Option<usize> {
        let mut chosen = None;
        let mut odds = 1;
        for (slot, stack) in items.iter().enumerate() {
            if stack.as_ref().is_some_and(|stack| !stack.is_empty()) {
                if RandomSource::next_int_bounded(&mut self.random, odds) == 0 {
                    chosen = Some(slot);
                }
                odds += 1;
            }
        }
        chosen
    }

    pub(in crate::world) fn spawn_item(&mut self, pos: Pos, facing: Direction, stack: ItemStack) {
        let step = facing.offset().map(f64::from);
        let position = std::array::from_fn(|axis| f64::from(pos[axis]) + CENTER + REACH * step[axis]);
        self.spawn_item_from(position, facing, ACCURACY, stack);
    }

    pub(in crate::world) fn spawn_item_from(&mut self, mut position: [f64; 3], facing: Direction, accuracy: f64, stack: ItemStack) {
        let delta = self.item_velocity(facing, accuracy);
        position[1] -= if facing.is_horizontal() { HORIZONTAL_DROP } else { VERTICAL_DROP };
        self.throw_item(position, delta, stack);
    }

    pub(crate) fn dispense_velocity(&mut self, facing: Direction) -> [f64; 3] {
        self.item_velocity(facing, ACCURACY)
    }

    fn item_velocity(&mut self, facing: Direction, accuracy: f64) -> [f64; 3] {
        let step = facing.offset().map(f64::from);
        let speed = self.random.next_double() * SPEED_SPREAD + SPEED_BASE;
        let spread = DEVIATION * accuracy;
        [
            self.random.triangle(step[0] * speed, spread),
            self.random.triangle(LIFT, spread),
            self.random.triangle(step[2] * speed, spread),
        ]
    }
}
