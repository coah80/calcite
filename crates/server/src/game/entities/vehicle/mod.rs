mod cargo;
mod hurt;

use calcite_data::entity_data_ids::{VEHICLE_ENTITY_DATA_ID_DAMAGE, VEHICLE_ENTITY_DATA_ID_HURT, VEHICLE_ENTITY_DATA_ID_HURTDIR};
use calcite_protocol::play::EntityValue;

pub use cargo::Cargo;
pub use hurt::{VehicleHurt, breaks, environmental_hit, hurt};

use super::data::SynchedData;
use super::entity::{Behavior, Entity};

pub const HURT_TIME: u8 = VEHICLE_ENTITY_DATA_ID_HURT;
pub const HURT_DIR: u8 = VEHICLE_ENTITY_DATA_ID_HURTDIR;
pub const DAMAGE: u8 = VEHICLE_ENTITY_DATA_ID_DAMAGE;

pub fn damage(data: &SynchedData) -> f32 {
    match data.get(DAMAGE) {
        EntityValue::Float(damage) => *damage,
        _ => 0.0,
    }
}

pub fn is_vehicle(kind: usize) -> bool {
    super::boat::is_boat(kind) || super::minecart::is_minecart(kind)
}

pub fn cargo(entity: &Entity) -> Option<&Cargo> {
    match &entity.behavior {
        Behavior::Boat(boat) => boat.cargo.as_deref(),
        Behavior::Minecart(cart) => cart.cargo.as_deref(),
        _ => None,
    }
}

pub fn cargo_mut(entity: &mut Entity) -> Option<&mut Cargo> {
    match &mut entity.behavior {
        Behavior::Boat(boat) => boat.cargo.as_deref_mut(),
        Behavior::Minecart(cart) => cart.cargo.as_deref_mut(),
        _ => None,
    }
}

pub fn heal(entity: &mut Entity) {
    let hurt_time = entity.data.int(HURT_TIME);
    if hurt_time > 0 {
        entity.data.set(HURT_TIME, EntityValue::Int(hurt_time - 1));
    }
    let damage = damage(&entity.data);
    if damage > 0.0 {
        entity.data.set(DAMAGE, EntityValue::Float(damage - 1.0));
    }
}
