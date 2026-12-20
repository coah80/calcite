use std::collections::HashMap;

use calcite_data::{BlockState, Direction};
use calcite_items::ItemStack;
use calcite_worldgen::feature::LevelReader;

use super::super::Level;
use super::super::blocks::Pos;
use super::super::interaction::is_true;
use super::inventory::Inventory;
use super::{ENABLED, MOVE_ITEM_SPEED, Through, Transfer};
use crate::physics::Aabb;

const SUCK_BOTTOM: f64 = 11.0 / 16.0;
const SUCK_TOP: f64 = 2.0;
const DOES_NOT_BLOCK_HOPPERS: &str = "minecraft:does_not_block_hoppers";

#[derive(Default)]
pub struct LooseItems {
    stacks: HashMap<i32, ItemStack>,
    near: HashMap<Pos, Vec<i32>>,
    touched: Vec<i32>,
}

impl LooseItems {
    pub fn add(&mut self, hopper: Pos, id: i32, stack: &ItemStack) {
        self.near.entry(hopper).or_default().push(id);
        self.stacks.entry(id).or_insert_with(|| stack.clone());
    }

    pub fn touched(mut self) -> Vec<(i32, ItemStack)> {
        let order = std::mem::take(&mut self.touched);
        order.into_iter().filter_map(|id| Some((id, self.stacks.remove(&id)?))).collect()
    }

    pub fn take_touched(&mut self) -> Vec<(i32, ItemStack)> {
        let order = std::mem::take(&mut self.touched);
        order.into_iter().filter_map(|id| Some((id, self.stacks.get(&id)?.clone()))).collect()
    }

    fn touch(&mut self, id: i32, stack: ItemStack) {
        self.stacks.insert(id, stack);
        self.touched.retain(|other| *other != id);
        self.touched.push(id);
    }
}

pub fn suck_area([x, y, z]: Pos) -> Aabb {
    let low = [f64::from(x), f64::from(y), f64::from(z)];
    Aabb::new([low[0], low[1] + SUCK_BOTTOM, low[2]], [low[0] + 1.0, low[1] + SUCK_TOP, low[2] + 1.0])
}

impl Level {
    pub fn lend_loose_items(&mut self, items: LooseItems) {
        self.containers.loose_items = items;
    }

    pub fn take_loose_items(&mut self) -> LooseItems {
        std::mem::take(&mut self.containers.loose_items)
    }

    pub fn take_touched_loose_items(&mut self) -> Vec<(i32, ItemStack)> {
        self.containers.loose_items.take_touched()
    }

    pub(in crate::world) fn has_touched_loose_items(&self) -> bool {
        !self.containers.loose_items.touched.is_empty()
    }

    pub fn hopper_catch(&mut self, pos: Pos, stack: &ItemStack) -> Option<ItemStack> {
        let state = self.block(pos);
        let mut left = None;
        self.try_move_items(pos, state, |level, mut own| {
            let rest = level.add_item(None, &mut own, stack.clone(), None);
            let taken = rest.is_none();
            left = Some(rest.unwrap_or_else(|| stack.copy_with_count(0)));
            taken
        });
        left
    }

    pub(super) fn try_move_items(&mut self, pos: Pos, state: BlockState, pull: impl FnMut(&mut Level, Inventory) -> bool) -> bool {
        if self.hopper_at(pos).is_none_or(|hopper| hopper.cooldown > 0) || !is_true(state, ENABLED) {
            return false;
        }
        let Some(own) = self.inventory_at(pos) else {
            return false;
        };
        self.move_items(pos, own, state, Through(pull))
    }

    pub(super) fn move_items(&mut self, pos: Pos, own: Inventory, state: BlockState, mut transfer: impl Transfer) -> bool {
        let mut changed = false;
        if !transfer.empty(self, own) {
            changed = transfer.eject(self, own, state);
        }
        if !transfer.full(self, own) {
            changed |= transfer.pull(self, own);
        }
        if changed {
            self.complete_hopper(pos);
        }
        changed
    }

    pub(crate) fn complete_hopper(&mut self, pos: Pos) {
        if let Some(hopper) = self.hopper_mut(pos) { hopper.cooldown = MOVE_ITEM_SPEED; }
        self.block_entity_changed(pos);
    }

    pub(crate) fn catch_stack(&mut self, mut own: Inventory, stack: &ItemStack) -> ItemStack {
        self.add_item(None, &mut own, stack.clone(), None).unwrap_or_else(|| stack.copy_with_count(0))
    }

    pub(crate) fn suck_loose_items(&mut self, own: Inventory) -> bool {
        let above = Direction::Up.relative(own.first);
        let state = self.block(above);
        if self.collision_shape_full_block(state, above) && !state.is_in_tag(DOES_NOT_BLOCK_HOPPERS) {
            return false;
        }
        let ids = self.containers.loose_items.near.get(&own.first).cloned().unwrap_or_default();
        for id in ids {
            let Some(stack) = self.containers.loose_items.stacks.get(&id).cloned().filter(|stack| !stack.is_empty()) else {
                continue;
            };
            let mut target = own;
            let left = self.add_item(None, &mut target, stack.clone(), None);
            let taken = left.is_none();
            self.containers.loose_items.touch(id, left.unwrap_or_else(|| stack.copy_with_count(0)));
            if taken {
                return true;
            }
        }
        false
    }
}
