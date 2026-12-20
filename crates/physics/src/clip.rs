use calcite_data::BlockState;

use crate::blocks::{
    collision_always_empty, collision_shape, interaction_shape, outline_always_empty, outline_shape, visual_always_empty, visual_shape,
};
use crate::context::CollisionContext;
use crate::fluid::{FluidState, fluid_shape};
use crate::getter::BlockGetter;
use crate::hit::BlockHitResult;
use crate::java::{floor, frac, lerp, sign};
use crate::shape::VoxelShape;
use crate::tuning::tuning;
use crate::vec::{approximate_nearest, distance_squared, length_squared, subtract};

const NUDGE: f64 = -1.0e-7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipBlock {
    Collider,
    Outline,
    Visual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipFluid {
    None,
    SourceOnly,
    Any,
    Water,
}

impl ClipFluid {
    pub fn can_pick(self, fluid: FluidState) -> bool {
        match self {
            ClipFluid::None => false,
            ClipFluid::SourceOnly => fluid.source,
            ClipFluid::Any => !fluid.is_empty(),
            ClipFluid::Water => fluid.is_in(&tuning().water),
        }
    }
}

pub struct ClipContext<'a> {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub block: ClipBlock,
    pub fluid: ClipFluid,
    pub collision: &'a CollisionContext,
}

impl ClipContext<'_> {
    pub fn clear_line(getter: &impl BlockGetter, from: [f64; 3], to: [f64; 3], collision: &CollisionContext) -> bool {
        traverse_blocks(from, to, |pos| {
            let state = getter.block_state(pos);
            if collision_always_empty(state) {
                return None;
            }
            collision_shape(state, getter, pos, collision).clip(from, to, pos).map(|_| ())
        }).is_none()
    }

    fn always_empty(&self, state: BlockState) -> bool {
        match self.block {
            ClipBlock::Collider => collision_always_empty(state),
            ClipBlock::Outline => outline_always_empty(state),
            ClipBlock::Visual => visual_always_empty(state),
        }
    }

    fn block_shape(&self, state: BlockState, getter: &impl BlockGetter, pos: [i32; 3]) -> VoxelShape {
        match self.block {
            ClipBlock::Collider => collision_shape(state, getter, pos, self.collision),
            ClipBlock::Outline => outline_shape(state, getter, pos, self.collision),
            ClipBlock::Visual => visual_shape(state, getter, pos, self.collision),
        }
    }
}

pub fn clip(getter: &impl BlockGetter, context: &ClipContext) -> BlockHitResult {
    traverse_blocks(context.from,context.to,|pos|clip_block(getter,context,pos))
        .unwrap_or_else(||miss(context.from,context.to))
}

pub fn clip_block(getter:&impl BlockGetter,context:&ClipContext,pos:[i32;3])->Option<BlockHitResult>{
    let state = getter.block_state(pos);
    let fluid = FluidState::of(state);
    let block_hit = if context.always_empty(state) {
        None
    } else {
        let block_shape = context.block_shape(state, getter, pos);
        clip_with_interaction_override(context.from, context.to, pos, &block_shape, state)
    };
    let fluid_hit = if context.fluid.can_pick(fluid) { fluid_shape(fluid, getter, pos).clip(context.from, context.to, pos) } else { None };
    if block_hit.is_none() && fluid_hit.is_none() {
        return None;
    }
    let distance = |hit: &Option<BlockHitResult>| hit.map_or(f64::MAX, |hit| distance_squared(context.from, hit.location));
    if distance(&block_hit) <= distance(&fluid_hit) { block_hit } else { fluid_hit }
}

fn miss(from: [f64; 3], to: [f64; 3]) -> BlockHitResult {
    BlockHitResult::missed(to, approximate_nearest(subtract(from, to)), to.map(floor))
}

pub fn clip_with_interaction_override(
    from: [f64; 3],
    to: [f64; 3],
    pos: [i32; 3],
    shape: &VoxelShape,
    state: BlockState,
) -> Option<BlockHitResult> {
    let hit = shape.clip(from, to, pos)?;
    match interaction_shape(state).clip(from, to, pos) {
        Some(over) if length_squared(subtract(over.location, from)) < length_squared(subtract(hit.location, from)) => {
            Some(hit.with_direction(over.direction))
        }
        _ => Some(hit),
    }
}

pub fn traverse_blocks<T>(from: [f64; 3], to: [f64; 3], mut visit: impl FnMut([i32; 3]) -> Option<T>) -> Option<T> {
    if same_point(from, to) {
        return None;
    }
    let end = [0, 1, 2].map(|axis| lerp(NUDGE, to[axis], from[axis]));
    let start = [0, 1, 2].map(|axis| lerp(NUDGE, from[axis], to[axis]));
    let mut current = start.map(floor);
    if let Some(found) = visit(current) {
        return Some(found);
    }
    let delta = subtract(end, start);
    let signs = delta.map(sign);
    let steps = [0, 1, 2].map(|axis| if signs[axis] == 0 { f64::MAX } else { f64::from(signs[axis]) / delta[axis] });
    let mut reach =
        [0, 1, 2].map(|axis| steps[axis] * if signs[axis] > 0 { 1.0 - frac(start[axis]) } else { frac(start[axis]) });
    while reach[0] <= 1.0 || reach[1] <= 1.0 || reach[2] <= 1.0 {
        let axis = if reach[0] < reach[1] {
            if reach[0] < reach[2] { 0 } else { 2 }
        } else if reach[1] < reach[2] {
            1
        } else {
            2
        };
        current[axis] += signs[axis];
        reach[axis] += steps[axis];
        if let Some(found) = visit(current) {
            return Some(found);
        }
    }
    None
}

fn same_point(first: [f64; 3], second: [f64; 3]) -> bool {
    (0..3).all(|axis| first[axis].is_nan() && second[axis].is_nan() || first[axis].to_bits() == second[axis].to_bits())
}
