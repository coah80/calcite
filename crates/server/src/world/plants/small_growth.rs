use calcite_data::{Block, BlockState, Direction};
use calcite_items::{ItemStack, Patch};
use calcite_random::{RandomSource, shuffle};
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::{MultifaceSpreader, pale_moss_topper};

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS};
use super::super::interaction::{is_true, with_bool};
use super::{HORIZONTAL, known, number, with_number};

const PICKLES: &str = "pickles";
const MAX_PICKLES: usize = 4;
const PICKLE_ODDS: i32 = 6;
const PICKLE_SPAN: i32 = 5;
const PICKLE_WIDEST: i32 = 2;
const WATERLOGGED: &str = "waterlogged";
const AMOUNT: &str = "flower_amount";
const MAX_AMOUNT: usize = 4;
const TIP: &str = "tip";
const BOTTOM: &str = "bottom";

fn lichen_spreader(block: Block) -> MultifaceSpreader {
    MultifaceSpreader { block, sculk: false, same_space: false }
}

impl Level {
    pub(super) fn sea_pickle_can_grow(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        is_true(state, WATERLOGGED) && known().coral_blocks.contains(self.block([x, y - 1, z]))
    }

    pub(super) fn grow_sea_pickles(&mut self, state: BlockState, pos: Pos) {
        let [x, y, z] = pos;
        let mut z_span = 1;
        let mut z_offset = 0;
        for dx in 0..PICKLE_SPAN {
            for dz in 0..z_span {
                for at_y in y - 1..y + 1 {
                    let at = [x - PICKLE_WIDEST + dx, at_y, z - z_offset + dz];
                    if at != pos && self.random.next_int_bounded(PICKLE_ODDS) == 0 && self.block(at).block() == known().water {
                        self.grow_sea_pickle_at(at);
                    }
                }
            }
            if dx < PICKLE_WIDEST {
                z_span += 2;
                z_offset += 1;
            } else {
                z_span -= 2;
                z_offset -= 1;
            }
        }
        self.set_block(pos, with_number(state, PICKLES, MAX_PICKLES), UPDATE_CLIENTS);
    }

    fn grow_sea_pickle_at(&mut self, [x, y, z]: Pos) {
        if known().coral_blocks.contains(self.block([x, y - 1, z])) {
            let pickles = self.random.next_int_bounded(MAX_PICKLES as i32) as usize + 1;
            self.set_block([x, y, z], with_number(known().sea_pickle, PICKLES, pickles), UPDATE_ALL);
        }
    }

    pub(super) fn spreadable_neighbour(&self, placed: BlockState, pos: Pos) -> bool {
        HORIZONTAL.iter().any(|&direction| self.can_spread_to(placed, direction.relative(pos)))
    }

    fn can_spread_to(&self, placed: BlockState, pos: Pos) -> bool {
        self.is_empty_block(pos) && can_survive(placed, self, pos)
    }

    pub(super) fn spread_to_neighbour(&mut self, survivor: BlockState, placed: BlockState, pos: Pos) {
        let mut directions = HORIZONTAL;
        shuffle(&mut directions, &mut self.random);
        if let Some(target) = directions.iter().map(|direction| direction.relative(pos)).find(|&at| self.can_spread_to(survivor, at)) {
            self.spread_block(pos, target, placed, UPDATE_ALL);
        }
    }

    pub(super) fn hanging_moss_can_grow(&self, state: BlockState, pos: Pos) -> bool {
        let grow = self.hanging_moss_growth(state, pos);
        self.block(grow).is_air() && self.is_inside_build_height(grow[1])
    }

    pub(super) fn grow_hanging_moss(&mut self, state: BlockState, pos: Pos) {
        let grow = self.hanging_moss_growth(state, pos);
        if self.block(grow).is_air() {
            self.spread_block(pos, grow, with_bool(state, TIP, true), UPDATE_ALL);
        }
    }

    fn hanging_moss_growth(&self, state: BlockState, [x, mut y, z]: Pos) -> Pos {
        while self.block([x, y - 1, z]).block() == state.block() {
            y -= 1;
        }
        [x, y - 1, z]
    }

    pub(super) fn grow_flower_bed(&mut self, state: BlockState, pos: Pos) -> Option<BlockState> {
        let amount = number(state, AMOUNT);
        if amount < MAX_AMOUNT {
            return Some(with_number(state, AMOUNT, amount + 1));
        }
        self.pop_resource(pos, ItemStack::new(state.block().item(), 1, Patch::default()));
        None
    }

    pub(super) fn mossy_carpet_can_grow(&mut self, state: BlockState, pos: Pos) -> bool {
        is_true(state, BOTTOM) && !pale_moss_topper(self, pos, |_| true).is_air()
    }

    pub(super) fn grow_mossy_carpet(&mut self, [x, y, z]: Pos) {
        let topper = pale_moss_topper(self, [x, y, z], |_| true);
        if !topper.is_air() {
            self.set_block([x, y + 1, z], topper, UPDATE_ALL);
        }
    }

    pub(super) fn glow_lichen_can_spread(&self, state: BlockState, pos: Pos) -> bool {
        let spreader = lichen_spreader(state.block());
        Direction::ALL.into_iter().any(|face| spreader.can_spread_from(self, state, pos, face.opposite()))
    }

    pub(super) fn spread_glow_lichen(&mut self, state: BlockState, pos: Pos) {
        let spreader = lichen_spreader(state.block());
        self.grow_feature(|level, random| spreader.spread_from_random_face(level, random, state, pos));
    }
}
