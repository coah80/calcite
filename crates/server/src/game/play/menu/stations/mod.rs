mod anvil;
mod beacon;
mod cartography;
mod enchanting;
mod enchantments;
mod grindstone;
mod loom;
mod smithing;
mod stonecutter;

use calcite_data::{UseRule, registry};
use calcite_items::ItemStack;

use super::super::PlayListener;
use super::layout::{Kind, Rule};
use super::{Acting, present};
use crate::world::blocks::Pos;

pub(super) use beacon::beacon_data;

const ITEMS: &str = "minecraft:item";
const SOUND_EVENTS: &str = "minecraft:sound_event";
const CRAFTED: &str = "minecraft:crafted";
const EMPTY_ITEM: &str = "minecraft:air";
const MAP_ID: &str = "minecraft:map_id";
const CARTOGRAPHY_ADDITIONS: [&str; 3] = ["minecraft:paper", "minecraft:map", "minecraft:glass_pane"];
const ENCHANTING_DATA: usize = 10;
const BEACON_DATA: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Station {
    Stonecutter,
    Loom,
    Cartography,
    Smithing,
    Grindstone,
    Anvil,
    Enchanting,
    Beacon,
}

#[derive(Default)]
pub(super) struct StationState {
    pub selected: i32,
    pub choices: Vec<usize>,
    pub input_item: Option<u32>,
    pub recipe: Option<u16>,
    pub cost: i32,
    pub item_name: Option<String>,
    pub repair_count: i32,
    pub only_renaming: bool,
    pub recipe_error: i32,
    pub last_sound: Option<u64>,
    offers: enchanting::Offers,
    approved: Option<Box<crate::game::plugins::smp_events::EnchantOffer>>,
}

impl StationState {
    pub(super) fn data(&self, station: Station) -> Vec<i32> {
        match station {
            Station::Stonecutter | Station::Loom => vec![self.selected],
            Station::Smithing => vec![self.recipe_error],
            Station::Anvil => vec![self.cost],
            Station::Enchanting => self.offers.data(),
            Station::Grindstone | Station::Cartography | Station::Beacon => Vec::new(),
        }
    }
}

impl Station {
    pub fn of(rule: UseRule) -> Option<Station> {
        match rule {
            UseRule::Stonecutter => Some(Station::Stonecutter),
            UseRule::Loom => Some(Station::Loom),
            UseRule::CartographyTable => Some(Station::Cartography),
            UseRule::SmithingTable => Some(Station::Smithing),
            UseRule::Grindstone => Some(Station::Grindstone),
            UseRule::Anvil => Some(Station::Anvil),
            UseRule::EnchantingTable => Some(Station::Enchanting),
            UseRule::Beacon => Some(Station::Beacon),
            _ => None,
        }
    }

    pub fn use_rule(self) -> UseRule {
        match self {
            Station::Stonecutter => UseRule::Stonecutter,
            Station::Loom => UseRule::Loom,
            Station::Cartography => UseRule::CartographyTable,
            Station::Smithing => UseRule::SmithingTable,
            Station::Grindstone => UseRule::Grindstone,
            Station::Anvil => UseRule::Anvil,
            Station::Enchanting => UseRule::EnchantingTable,
            Station::Beacon => UseRule::Beacon,
        }
    }

    pub fn inputs(self) -> usize {
        match self {
            Station::Stonecutter | Station::Beacon => 1,
            Station::Smithing | Station::Loom => 3,
            Station::Grindstone | Station::Anvil | Station::Cartography | Station::Enchanting => 2,
        }
    }

    pub fn has_result(self) -> bool {
        !matches!(self, Station::Enchanting | Station::Beacon)
    }

    pub fn data_count(self) -> usize {
        match self {
            Station::Grindstone | Station::Cartography => 0,
            Station::Enchanting => ENCHANTING_DATA,
            Station::Beacon => BEACON_DATA,
            _ => 1,
        }
    }

    pub fn menu_type(self) -> &'static str {
        match self {
            Station::Stonecutter => "minecraft:stonecutter",
            Station::Loom => "minecraft:loom",
            Station::Cartography => "minecraft:cartography_table",
            Station::Smithing => "minecraft:smithing",
            Station::Grindstone => "minecraft:grindstone",
            Station::Anvil => "minecraft:anvil",
            Station::Enchanting => "minecraft:enchantment",
            Station::Beacon => "minecraft:beacon",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Station::Stonecutter => "container.stonecutter",
            Station::Loom => "container.loom",
            Station::Cartography => "container.cartography_table",
            Station::Smithing => "container.upgrade",
            Station::Grindstone => "container.grindstone_title",
            Station::Anvil => "container.repair",
            Station::Enchanting => "container.enchant",
            Station::Beacon => "container.beacon",
        }
    }

    pub fn stat(self) -> Option<&'static str> {
        match self {
            Station::Stonecutter => Some("minecraft:interact_with_stonecutter"),
            Station::Loom => Some("minecraft:interact_with_loom"),
            Station::Cartography => Some("minecraft:interact_with_cartography_table"),
            Station::Smithing => Some("minecraft:interact_with_smithing_table"),
            Station::Grindstone => Some("minecraft:interact_with_grindstone"),
            Station::Anvil => Some("minecraft:interact_with_anvil"),
            Station::Beacon => Some("minecraft:interact_with_beacon"),
            Station::Enchanting => None,
        }
    }

    pub fn single_item_slot(self, slot: usize) -> bool {
        matches!(self, Station::Enchanting | Station::Beacon) && slot == 0
    }

    pub fn excluded_from_pickup_all(self) -> bool {
        matches!(self, Station::Stonecutter | Station::Smithing | Station::Cartography)
    }
}

fn cartography_may_place(slot: usize, stack: &ItemStack) -> bool {
    if slot == 0 {
        return stack.component(MAP_ID).is_some();
    }
    CARTOGRAPHY_ADDITIONS.iter().any(|name| calcite_data::entry_id(ITEMS, name) == Some(stack.item))
}

fn item_name(stack: &ItemStack) -> &'static str {
    if stack.is_empty() {
        return EMPTY_ITEM;
    }
    registry(ITEMS)
        .and_then(|items| items.name_of(stack.item as usize))
        .expect("items are registered")
}

fn sound_event(name: &str) -> u32 {
    registry(SOUND_EVENTS)
        .and_then(|events| events.id_of(name))
        .expect("vanilla has this sound") as u32
}

impl PlayListener {
    fn station(&self) -> Option<(Pos, Station)> {
        match self.menus.active().kind {
            Kind::Station { pos, station } => Some((pos, station)),
            _ => None,
        }
    }

    fn input(&self, slot: usize) -> Option<&ItemStack> {
        self.menus.active().contents.craft.get(slot)?.as_ref()
    }

    fn set_input(&mut self, slot: usize, stack: Option<ItemStack>, acting: &mut Acting) {
        self.menus.active_mut().contents.craft[slot] = present(stack);
        self.station_changed(acting);
    }

    fn set_product(&mut self, stack: Option<ItemStack>) {
        self.menus.active_mut().contents.result = present(stack);
    }

    fn state(&mut self) -> &mut StationState {
        &mut self.menus.active_mut().contents.station
    }

    pub(super) fn award_crafted(&mut self, stack: &ItemStack, count: i32, acting: &mut Acting) {
        self.award_named_stat(CRAFTED, item_name(stack), count, acting.commands, acting.scores);
    }

    fn station_sound(&mut self, pos: Pos, name: &str, once_per_tick: bool, acting: &mut Acting) {
        let game_time = acting.shared.world.data.game_time as u64;
        if once_per_tick && self.state().last_sound == Some(game_time) {
            return;
        }
        if once_per_tick {
            self.state().last_sound = Some(game_time);
        }
        self.play_at_station(pos, name, 1.0, acting);
    }

    fn play_at_station(&mut self, pos: Pos, name: &str, pitch: f32, acting: &mut Acting) {
        let level = acting.world_level_mut();
        level.play_sound(sound_event(name), pos, 1.0, pitch);
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(acting.commands, effects);
    }

    fn station_event(&mut self, pos: Pos, kind: i32, acting: &mut Acting) {
        let level = acting.world_level_mut();
        level.level_event(kind, pos, 0);
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(acting.commands, effects);
    }

    pub(super) fn station_may_place(&self, station: Station, slot: usize, stack: &ItemStack) -> bool {
        match station {
            Station::Smithing => smithing::may_place(slot, stack),
            Station::Grindstone => grindstone::may_place(stack),
            Station::Loom => loom::may_place(slot, stack),
            Station::Cartography => cartography_may_place(slot, stack),
            Station::Enchanting => enchanting::may_place(slot, stack),
            Station::Beacon => beacon::may_place(stack),
            Station::Stonecutter | Station::Anvil => true,
        }
    }

    pub(super) fn product_may_pickup(&self, station: Station) -> bool {
        match station {
            Station::Anvil => self.anvil_may_pickup(),
            _ => true,
        }
    }

    pub(super) fn station_changed(&mut self, acting: &mut Acting) {
        let Some((_, station)) = self.station() else {
            return;
        };
        match station {
            Station::Stonecutter => self.stonecutter_changed(),
            Station::Loom => self.loom_changed(acting),
            Station::Cartography => self.cartography_changed(acting),
            Station::Beacon => {}
            Station::Smithing => self.smithing_changed(),
            Station::Grindstone => self.grindstone_changed(),
            Station::Anvil => self.anvil_changed(acting),
            Station::Enchanting => self.enchanting_changed(acting),
        }
    }

    pub(super) fn station_opened(&mut self) {
        if let Some((_, Station::Enchanting)) = self.station() {
            let seed = self.carried.xp_seed();
            self.state().offers = enchanting::Offers::opened(seed);
        }
    }

    pub(super) fn take_product(&mut self, station: Station, taken: &ItemStack, acting: &mut Acting) {
        match station {
            Station::Stonecutter => self.take_cut(taken, acting),
            Station::Loom => self.take_layered(acting),
            Station::Cartography => self.take_charted(acting),
            Station::Enchanting | Station::Beacon => {}
            Station::Smithing => self.take_smithed(taken, acting),
            Station::Grindstone => self.take_ground(acting),
            Station::Anvil => self.take_repaired(acting),
        }
    }

    pub(super) fn before_product_take(&mut self, index: usize, acting: &mut Acting) {
        if self.rule(index) == Rule::Product(Station::Cartography) {
            self.chart_product(acting);
        }
    }

    pub(super) fn station_moves(&self, station: Station, index: usize, clicked: &ItemStack) -> Option<(usize, usize, bool)> {
        if station == Station::Enchanting {
            return Some(enchanting::moves(index, clicked));
        }
        if station == Station::Beacon {
            return Some(self.beacon_moves(index, clicked));
        }
        let inputs = station.inputs();
        let inventory = inputs + usize::from(station.has_result());
        let hotbar = inventory + 27;
        let end = hotbar + 9;
        Some(match index {
            _ if station.has_result() && index == inputs => (inventory, end, true),
            _ if index < inputs => (inventory, end, false),
            _ => match self.station_accepts(station, clicked) {
                Some(slots) => slots,
                None if index < hotbar => (hotbar, end, false),
                None => (inventory, hotbar, false),
            },
        })
    }

    fn station_accepts(&self, station: Station, clicked: &ItemStack) -> Option<(usize, usize, bool)> {
        match station {
            Station::Stonecutter => stonecutter::accepts(clicked).then_some((0, 1, false)),
            Station::Loom => (0..3).find(|&slot| loom::may_place(slot, clicked)).map(|slot| (slot, slot + 1, false)),
            Station::Cartography => (0..2).find(|&slot| cartography_may_place(slot, clicked)).map(|slot| (slot, slot + 1, false)),
            Station::Smithing => self.smithing_accepts(clicked).then_some((0, 3, false)),
            Station::Grindstone => {
                let full = self.input(0).is_some() && self.input(1).is_some();
                (!full).then_some((0, 2, false))
            }
            Station::Anvil => Some((0, 2, false)),
            Station::Enchanting | Station::Beacon => None,
        }
    }

    pub(super) fn station_button(&mut self, button: i32, acting: &mut Acting) -> bool {
        match self.station() {
            Some((_, Station::Stonecutter)) => self.select_cut(button, acting),
            Some((_, Station::Loom)) => self.select_pattern(button),
            Some((_, Station::Enchanting)) => self.enchant(button, acting),
            _ => false,
        }
    }

    pub(super) fn rename_item(&mut self, name: &str, acting: &mut Acting) {
        if let Some((_, Station::Anvil)) = self.station()
            && self.menu_still_valid(acting.shared)
        {
            self.anvil_rename(name, acting);
        }
    }
}
