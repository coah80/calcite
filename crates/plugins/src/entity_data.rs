use calcite_nbt::{Compound, Tag};

pub enum EntityEdit<'a> {
    Set(&'a str, Tag),
    Merge(&'a str, Compound),
    Remove(&'a str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntitySetting {
    Gravity,
    Persistent,
    VisibleByDefault,
    RemoveWhenFarAway,
    Ai,
    Collidable,
    PickupItems,
    Adult,
    Tamed,
    Angry,
    Screaming,
    Incendiary,
}

#[derive(Clone, Copy)]
pub enum ArrowSetting {
    Pierce,
    Pickup,
    Knockback,
}

pub trait EntityData {
    fn entity_setting(
        &mut self,
        uuid: u128,
        property: EntitySetting,
        change: Option<bool>,
    ) -> Option<bool>;
    fn arrow_setting(
        &mut self,
        uuid: u128,
        property: ArrowSetting,
        change: Option<i32>,
    ) -> Option<i32>;
    fn equipment_drop_chance(
        &mut self,
        uuid: u128,
        slot: calcite_items::EquipmentSlot,
        chance: Option<f32>,
    ) -> Option<f32>;
    fn equipment_item(
        &mut self,
        uuid: u128,
        slot: calcite_items::EquipmentSlot,
        item: Option<&crate::Item>,
        silent: bool,
    ) -> Option<crate::Item>;
    fn launch_projectile(
        &mut self,
        shooter: u128,
        kind: &str,
        velocity: Option<[f64; 3]>,
    ) -> Option<u128>;
    fn firework_item(&mut self, uuid: u128, item: Option<crate::Item>) -> Option<crate::Item>;
    fn edit_entity(&mut self, uuid: u128, edit: EntityEdit<'_>) -> bool;
    fn interpolation_delay(&self, uuid: u128) -> Option<i32>;
    fn armor_stand_can_move(&self, uuid: u128) -> Option<bool>;
    fn set_armor_stand_can_move(&mut self, uuid: u128, can_move: bool) -> bool;
}
