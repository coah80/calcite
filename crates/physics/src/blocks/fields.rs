use std::sync::{LazyLock, PoisonError, RwLock};

use calcite_data::Block;

use crate::{VoxelShape, box_shape, state_collision_shape};

pub static BAMBOO: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:bamboo").unwrap());

pub struct ShapeField {
    value: RwLock<Option<VoxelShape>>,
    initial: fn() -> VoxelShape,
}

impl ShapeField {
    const fn new(initial: fn() -> VoxelShape) -> Self {
        Self {
            value: RwLock::new(None),
            initial,
        }
    }

    pub fn get(&self) -> VoxelShape {
        self.value
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(self.initial)
    }

    pub fn set(&self, shape: Option<VoxelShape>) {
        *self.value.write().unwrap_or_else(PoisonError::into_inner) = shape;
    }
}

pub static BAMBOO_COLLISION: ShapeField = ShapeField::new(|| state_collision_shape(BAMBOO.default_state()));
pub static DRIP_SPACE: ShapeField = ShapeField::new(|| box_shape([0.375, 0.0, 0.375], [0.625, 1.0, 0.625]));
