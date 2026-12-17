mod aabb;
mod blocks;
mod clip;
mod collide;
mod collisions;
mod context;
mod fluid;
mod getter;
mod hit;
mod intersected;
mod java;
mod shape;
mod support;
mod tables;
mod tuning;
mod vec;

pub use aabb::Aabb;
pub use blocks::fields as shape_fields;
pub use blocks::{
    SupportType, block_collision_shape, collision_shape, entity_can_stand_on, entity_can_stand_on_face, has_collision_face, interaction_shape, is_collision_face_full, is_collision_shape_full_block, is_face_sturdy, is_redstone_conductor, is_suffocating, offset, outline_shape,
    state_collision_shape, visual_shape,
};
pub use clip::{ClipBlock, ClipContext, ClipFluid, clip, clip_block, clip_with_interaction_override, traverse_blocks};
pub use collide::{BorderShape, Mover, collide, collide_with_shapes};
pub use collisions::{BlockCollisions, find_supporting_block, no_block_collision};
pub use context::{CollidingEntity, CollisionContext, EntityContext, strider_liquid_shape};
pub use fluid::{FluidState, fluid_shape};
pub use getter::{BlockEntityShape, BlockGetter, CollisionGetter, MovingPiston, SectionShapes};
pub use hit::{BlockHitResult, EntityHitResult, HitResult};
pub use intersected::{axis_step_order, blocks_intersected_between, collided_along_vector};
pub use shape::{BooleanOp, BoxShape, EPSILON, VoxelShape, box_shape, collide_all, create, join, join_is_not_empty, join_unoptimized, or};
pub use support::{AFFECTING_OFFSET, SUPPORT_OFFSET, on_pos_below};
pub use vec::{approximate_nearest, horizontal_squared, length_squared};
