use crate::{Border, Location};

#[derive(Clone, Copy, Debug)]
pub enum CooldownGroup<'a> {
    Item(&'a calcite_items::ItemStack),
    Key(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BorderChange {
    Size { from: f64, size: f64, ticks: i64 },
    Center([f64; 2]),
    Damage(f64),
    Buffer(f64),
    WarningDistance(i32),
    WarningTime(i32),
}

#[derive(Clone, Copy, Debug)]
pub enum PlayerBorder {
    World,
    Virtual {
        border: Border,
        target: f64,
        remaining: i64,
    },
    Change(BorderChange),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    pub location: Location,
    pub power: f32,
    pub fire: bool,
    pub breaks: bool,
    pub exclude_source: bool,
    pub source: Option<u128>,
}

#[derive(Clone, Copy, Default)]
pub struct BreakOptions {
    pub effect: bool,
    pub experience: bool,
    pub force_effect: bool,
}

pub trait Gameplay {
    fn stop_sound(&self, target: u128, sound: Option<&str>, source: Option<i32>) -> bool;
    fn open_book(&self, player: u128, book: &calcite_items::ItemStack) -> bool;
    fn swing_hand(&mut self, uuid: u128, off_hand: bool) -> bool;
    fn item_cooldown(&self, player: u128, group: CooldownGroup<'_>) -> Option<i32>;
    fn set_item_cooldown(&mut self, player: u128, group: CooldownGroup<'_>, ticks: i32) -> bool;
    fn set_held_slot(&mut self, player: u128, slot: i32) -> bool;
    fn break_naturally(
        &mut self,
        world: usize,
        pos: [i32; 3],
        tool: Option<&calcite_items::ItemStack>,
        options: BreakOptions,
    ) -> bool;
    fn strike_lightning(&mut self, location: Location, effect: bool) -> Option<u128>;
    fn create_explosion(&mut self, blast: Blast) -> bool;
    fn change_border(&mut self, world: usize, change: BorderChange) -> bool;
    fn player_border(&mut self, player: u128, border: PlayerBorder) -> bool;
}
