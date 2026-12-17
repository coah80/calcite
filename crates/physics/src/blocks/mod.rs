pub mod fields;
mod rules;

use calcite_data::{BlockState, Direction};

use crate::context::CollisionContext;
use crate::getter::BlockGetter;
use crate::java::seed;
use calcite_math::java_clamp;
use crate::shape::{BooleanOp, VoxelShape, box_shape, join, join_is_not_empty};
use crate::tables::{BLOCK_SHAPE_RULES, BlockShapeRule, SHAPES, STATE_SHAPES, StateShapes};

const COLLISION_MOVES: u8 = 1;
const OUTLINE_MOVES: u8 = 2;
const VISUAL_FOLLOWS_COLLISION: u8 = 4;
const VISUAL_MOVES: u8 = 8;

const RULE_SCAFFOLDING: u8 = 1;
const RULE_POWDER_SNOW: u8 = 2;
const RULE_LIQUID: u8 = 3;
const RULE_MOVING_PISTON: u8 = 4;
const RULE_LIGHT: u8 = 5;
const RULE_SHULKER_BOX: u8 = 6;

const PIXEL: f64 = 1.0 / 16.0;
const CENTER_SUPPORT: [[f64; 3]; 2] = [[7.0, 0.0, 7.0], [9.0, 10.0, 9.0]];
const RIGID_HOLE: [[f64; 3]; 2] = [[2.0, 0.0, 2.0], [14.0, 16.0, 14.0]];

const OFFSET_XZ: u8 = 1;
const OFFSET_XYZ: u8 = 2;
const OFFSET_CENTER: f64 = 0.5;
const OFFSET_SCALE: f64 = 0.5;
const OFFSET_STEPS: f32 = 15.0;

fn entry(state: BlockState) -> &'static StateShapes {
    &STATE_SHAPES[usize::from(state.id())]
}

fn rule(state: BlockState) -> &'static BlockShapeRule {
    &BLOCK_SHAPE_RULES[usize::from(state.block().id())]
}

fn table(id: u16) -> VoxelShape {
    VoxelShape::of_static(&SHAPES[usize::from(id)])
}

fn placed(state: BlockState, id: u16, moves: bool, pos: [i32; 3]) -> VoxelShape {
    let shape = table(id);
    if moves { shape.moved(offset(state, pos)) } else { shape }
}

pub fn offset(state: BlockState, [x, _, z]: [i32; 3]) -> [f64; 3] {
    let rule = rule(state);
    if rule.offset != OFFSET_XZ && rule.offset != OFFSET_XYZ {
        return [0.0; 3];
    }
    let seed = seed(x, 0, z);
    let step = |shift: i64| f64::from((seed >> shift & 15) as f32 / OFFSET_STEPS);
    let horizontal = f64::from(rule.max_horizontal);
    let x = java_clamp((step(0) - OFFSET_CENTER) * OFFSET_SCALE, -horizontal, horizontal);
    let z = java_clamp((step(8) - OFFSET_CENTER) * OFFSET_SCALE, -horizontal, horizontal);
    let y = if rule.offset == OFFSET_XYZ { (step(4) - 1.0) * f64::from(rule.max_vertical) } else { 0.0 };
    [x, y, z]
}

pub(crate) fn collision_always_empty(state: BlockState) -> bool {
    entry(state).collision == 0 && rule(state).rule == 0
}

pub(crate) fn outline_always_empty(state: BlockState) -> bool {
    entry(state).outline == 0 && !matches!(rule(state).rule, RULE_SCAFFOLDING | RULE_LIGHT | RULE_SHULKER_BOX)
}

pub(crate) fn visual_always_empty(state: BlockState) -> bool {
    let entry = entry(state);
    if entry.flags & VISUAL_FOLLOWS_COLLISION != 0 { collision_always_empty(state) } else { entry.visual == 0 }
}

pub fn collision_shape(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> VoxelShape {
    let entry = entry(state);
    if entry.flags & COLLISION_MOVES != 0 && state.block() == *fields::BAMBOO {
        return fields::BAMBOO_COLLISION.get().moved(offset(state, pos));
    }
    match rule(state).rule {
        RULE_SCAFFOLDING => rules::scaffolding(entry.detail, pos, context),
        RULE_POWDER_SNOW => rules::powder_snow(table(entry.outline), pos, context),
        RULE_LIQUID => rules::liquid(state, entry.detail, getter, pos, context),
        RULE_MOVING_PISTON => rules::moving_piston(getter, pos),
        RULE_SHULKER_BOX => rules::shulker_box(entry.detail, getter, pos),
        _ => placed(state, entry.collision, entry.flags & COLLISION_MOVES != 0, pos),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportType {
    Full,
    Center,
    Rigid,
}

pub fn is_face_sturdy(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], direction: Direction, support: SupportType) -> bool {
    if rule(state).rule == RULE_SHULKER_BOX
        && let Some(base) = rules::open_shulker_base(entry(state).detail, getter, pos)
    {
        return direction == base;
    }
    if state.has_dynamic_shape() && (rule(state).rule == RULE_MOVING_PISTON || entry(state).flags & COLLISION_MOVES != 0) {
        return shape_supports(&block_collision_shape(state, getter, pos), direction, support);
    }
    match support {
        SupportType::Full => state.is_face_sturdy(direction),
        SupportType::Center => state.is_face_sturdy_center(direction),
        SupportType::Rigid => state.is_face_sturdy_rigid(direction),
    }
}

fn shape_supports(shape: &VoxelShape, direction: Direction, support: SupportType) -> bool {
    let axis = direction.axis();
    let positive = direction.offset()[axis] > 0;
    let pixels = |[min, max]: [[f64; 3]; 2]| box_shape(min.map(|value| value * PIXEL), max.map(|value| value * PIXEL));
    let required = match support {
        SupportType::Full => return shape.is_face_full(axis, positive),
        SupportType::Center => pixels(CENTER_SUPPORT),
        SupportType::Rigid => join(&VoxelShape::block(), &pixels(RIGID_HOLE), BooleanOp::ONLY_FIRST),
    };
    !join_is_not_empty(&shape.face_shape(axis, positive), &required, BooleanOp::ONLY_SECOND)
}

pub fn has_collision_face(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], direction: Direction) -> bool {
    let axis = direction.axis();
    !block_collision_shape(state, getter, pos).face_shape(axis, direction.offset()[axis] > 0).is_empty()
}

pub fn is_redstone_conductor(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3]) -> bool {
    if rule(state).rule == RULE_SHULKER_BOX {
        return is_collision_shape_full_block(state, getter, pos);
    }
    state.is_redstone_conductor()
}

pub fn is_collision_shape_full_block(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3]) -> bool {
    if !state.has_dynamic_shape() {
        return state.is_collision_shape_full_block();
    }
    !join_is_not_empty(&VoxelShape::block(), &block_collision_shape(state, getter, pos), BooleanOp::NOT_SAME)
}

pub fn is_suffocating(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3]) -> bool {
    if rule(state).rule == RULE_SHULKER_BOX && rules::open_shulker_base(entry(state).detail, getter, pos).is_some() {
        return false;
    }
    state.is_suffocating()
}

pub fn is_collision_face_full(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], direction: Direction) -> bool {
    let axis = direction.axis();
    block_collision_shape(state, getter, pos).is_face_full(axis, direction.offset()[axis] > 0)
}

pub fn entity_can_stand_on(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> bool {
    entity_can_stand_on_face(state, getter, pos, context, Direction::Up)
}

pub fn entity_can_stand_on_face(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext, direction: Direction) -> bool {
    let axis = direction.axis();
    collision_shape(state, getter, pos, context).is_face_full(axis, direction.offset()[axis] > 0)
}

pub fn state_collision_shape(state: BlockState) -> VoxelShape {
    table(entry(state).collision)
}

pub fn block_collision_shape(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3]) -> VoxelShape {
    if state.has_dynamic_shape() {
        collision_shape(state, getter, pos, &CollisionContext::empty())
    } else {
        table(entry(state).collision)
    }
}

pub fn outline_shape(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> VoxelShape {
    let entry = entry(state);
    let rule = rule(state);
    match rule.rule {
        RULE_SCAFFOLDING | RULE_LIGHT if context.is_holding_item(rule.item) => VoxelShape::block(),
        RULE_SHULKER_BOX => rules::shulker_box(entry.detail, getter, pos),
        _ => placed(state, entry.outline, entry.flags & OUTLINE_MOVES != 0, pos),
    }
}

pub fn visual_shape(state: BlockState, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> VoxelShape {
    let entry = entry(state);
    if entry.flags & VISUAL_FOLLOWS_COLLISION != 0 {
        collision_shape(state, getter, pos, context)
    } else {
        placed(state, entry.visual, entry.flags & VISUAL_MOVES != 0, pos)
    }
}

pub fn interaction_shape(state: BlockState) -> VoxelShape {
    table(entry(state).interaction)
}
