use calcite_data::{CookingKind, registry};
use calcite_items::EquipmentSlot;

use super::stations::Station;
use crate::world::blocks::Pos;

const MENU_TYPES: &str = "minecraft:menu";
const ROW: usize = 9;
const MAIN_SLOTS: usize = 27;
const HOTBAR_SLOTS: usize = 9;
const STANDARD_SLOTS: usize = MAIN_SLOTS + HOTBAR_SLOTS;
const CHEST_SIZE: usize = 27;
const DISPENSER_SIZE: usize = 9;
const HOPPER_SIZE: usize = 5;
const BREWING_SIZE: usize = 5;
const BREWING_DATA: usize = 4;
const BOTTLE_SLOTS: usize = 3;
const REAGENT_SLOT: usize = 3;
const FURNACE_SIZE: usize = 3;
const FURNACE_DATA: usize = 4;
const LECTERN_SLOTS: usize = 1;
const LECTERN_DATA: usize = 1;
const JUKEBOX_DATA: usize = 1;
const CRAFTER_SIZE: usize = 9;
const CRAFTER_DATA: usize = 10;
const MERCHANT_PAYMENTS: usize = 2;
const INVENTORY_SLOTS: usize = 46;
const CRAFTING_SLOTS: usize = 46;
const ARMOR: [EquipmentSlot; 4] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
];
const MOUNT_GEAR: [EquipmentSlot; 2] = [EquipmentSlot::Saddle, EquipmentSlot::Body];
const MOUNT_ROWS: usize = 3;
const HEAD_CONTAINER_SLOT: usize = 39;
const OFFHAND_CONTAINER_SLOT: usize = 40;

pub const RESULT_SLOT: usize = 0;
pub const CRAFT_START: usize = 1;
pub const ARMOR_START: usize = 5;
pub const ARMOR_END: usize = 9;
pub const MAIN_START: usize = 9;
pub const MAIN_END: usize = 36;
pub const HOTBAR_START: usize = 36;
pub const HOTBAR_END: usize = 45;
pub const OFFHAND_SLOT: usize = 45;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Storage {
    Plugin { size:usize, menu:i32 },
    Block(Pos),
    Double(Pos, Pos),
    Ender(Pos),
    Entity(i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Inventory,
    Crafting(Pos),
    Chest { rows: usize, storage: Storage, jukebox: Option<(Pos, u64)> },
    ShulkerBox(Pos),
    Dispenser(Pos),
    Hopper(Pos),
    HopperCart(i32),
    Brewing(Pos),
    Furnace { pos: Pos, cooking: CookingKind },
    Station { pos: Pos, station: Station },
    Lectern(Pos),
    Crafter(Pos),
    Mount { id: i32, columns: usize, inventory: u32 },
    Merchant(i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Plugin(usize),
    Result,
    Craft(usize),
    Inventory(usize),
    Block(Pos, usize),
    Ender(usize),
    Entity(i32, usize),
    Gear(i32, EquipmentSlot),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    Plain,
    Result,
    Craft,
    Armor(EquipmentSlot),
    Offhand,
    Shulker,
    Fuel,
    FurnaceResult,
    Potion,
    Reagent,
    BrewingFuel,
    Input(Station, usize),
    Product(Station),
    Lectern,
    CrafterGrid(usize),
    Preview,
    Gear(EquipmentSlot),
    Payment,
    Trade,
}

fn standard(offset: usize) -> Place {
    if offset < MAIN_SLOTS {
        Place::Inventory(HOTBAR_SLOTS + offset)
    } else {
        Place::Inventory(offset - MAIN_SLOTS)
    }
}

impl Storage {
    fn place(self, index: usize) -> Place {
        match self {
            Storage::Plugin { .. } => Place::Plugin(index),
            Storage::Block(pos) => Place::Block(pos, index),
            Storage::Double(first, _) if index < CHEST_SIZE => Place::Block(first, index),
            Storage::Double(_, second) => Place::Block(second, index - CHEST_SIZE),
            Storage::Ender(_) => Place::Ender(index),
            Storage::Entity(id) => Place::Entity(id, index),
        }
    }

    pub fn positions(self) -> Vec<Pos> {
        match self {
            Storage::Block(pos) | Storage::Ender(pos) => vec![pos],
            Storage::Double(first, second) => vec![first, second],
            Storage::Entity(_) | Storage::Plugin { .. } => Vec::new(),
        }
    }
}

impl Kind {
    pub(in crate::game) fn inventory_type(self, level: &crate::world::Level) -> &'static str {
        match self {
            Kind::Inventory => "CRAFTING",
            Kind::Crafting(_) => "WORKBENCH",
            Kind::Chest { storage: Storage::Ender(_), .. } => "ENDER_CHEST",
            Kind::Chest { jukebox: Some(_), .. } => "JUKEBOX",
            Kind::Chest { storage: Storage::Block(pos), .. } if level.block(pos).block().name() == "minecraft:barrel" => "BARREL",
            Kind::Chest { .. } | Kind::Mount { .. } => "CHEST",
            Kind::ShulkerBox(_) => "SHULKER_BOX",
            Kind::Dispenser(pos) if level.block(pos).block().name() == "minecraft:dropper" => "DROPPER",
            Kind::Dispenser(_) => "DISPENSER",
            Kind::Hopper(_) | Kind::HopperCart(_) => "HOPPER",
            Kind::Brewing(_) => "BREWING",
            Kind::Furnace { cooking, .. } => match cooking {
                CookingKind::Blasting => "BLAST_FURNACE",
                CookingKind::Smoking => "SMOKER",
                CookingKind::Smelting | CookingKind::Campfire => "FURNACE",
            },
            Kind::Station { station, .. } => match station {
                Station::Anvil => "ANVIL",
                Station::Stonecutter => "STONECUTTER",
                Station::Loom => "LOOM",
                Station::Cartography => "CARTOGRAPHY",
                Station::Smithing => "SMITHING",
                Station::Grindstone => "GRINDSTONE",
                Station::Enchanting => "ENCHANTING",
                Station::Beacon => "BEACON",
            },
            Kind::Lectern(_) => "LECTERN",
            Kind::Crafter(_) => "CRAFTER",
            Kind::Merchant(_) => "MERCHANT",
        }
    }

    pub(in crate::game) fn top_size(self) -> i32 {
        if self.crafts() { self.input_count() as i32 + 1 } else { self.container_size() as i32 }
    }

    pub fn slot_count(self) -> usize {
        match self {
            Kind::Inventory => INVENTORY_SLOTS,
            Kind::Crafting(_) => CRAFTING_SLOTS,
            Kind::Lectern(_) => LECTERN_SLOTS,
            Kind::Crafter(_) => CRAFTER_SIZE + STANDARD_SLOTS + 1,
            _ => self.container_size() + STANDARD_SLOTS,
        }
    }

    pub fn container_size(self) -> usize {
        match self {
            Kind::Inventory | Kind::Crafting(_) => 0,
            Kind::Chest { storage: Storage::Plugin {size,..}, .. } => size,
            Kind::Chest { rows, .. } => rows * ROW,
            Kind::ShulkerBox(_) => CHEST_SIZE,
            Kind::Dispenser(_) => DISPENSER_SIZE,
            Kind::Hopper(_) | Kind::HopperCart(_) => HOPPER_SIZE,
            Kind::Brewing(_) => BREWING_SIZE,
            Kind::Furnace { .. } => FURNACE_SIZE,
            Kind::Station { station, .. } => station.inputs() + usize::from(station.has_result()),
            Kind::Lectern(_) => LECTERN_SLOTS,
            Kind::Crafter(_) => CRAFTER_SIZE,
            Kind::Mount { columns, .. } => MOUNT_GEAR.len() + columns * MOUNT_ROWS,
            Kind::Merchant(_) => MERCHANT_PAYMENTS + 1,
        }
    }

    pub fn input_count(self) -> usize {
        match self {
            Kind::Inventory | Kind::Crafting(_) => self.grid_size() * self.grid_size(),
            Kind::Station { station, .. } => station.inputs(),
            Kind::Merchant(_) => MERCHANT_PAYMENTS,
            _ => 0,
        }
    }

    pub fn data_count(self) -> usize {
        match self {
            Kind::Furnace { .. } => FURNACE_DATA,
            Kind::Brewing(_) => BREWING_DATA,
            Kind::Station { station, .. } => station.data_count(),
            Kind::Lectern(_) => LECTERN_DATA,
            Kind::Crafter(_) => CRAFTER_DATA,
            Kind::Chest { jukebox: Some(_), .. } => JUKEBOX_DATA,
            _ => 0,
        }
    }

    pub fn grid_size(self) -> usize {
        match self {
            Kind::Crafting(_) => 3,
            _ => 2,
        }
    }

    pub fn crafts(self) -> bool {
        matches!(self, Kind::Inventory | Kind::Crafting(_))
    }

    pub fn menu_type(self) -> i32 {
        let name = match self {
            Kind::Inventory => return -1,
            Kind::Crafting(_) => "minecraft:crafting",
            Kind::Chest { jukebox: Some(_), .. } => "minecraft:jukebox",
            Kind::Chest {storage:Storage::Plugin {menu,..},..} => return menu,
            Kind::Chest { rows, .. } => match rows {
                1 => "minecraft:generic_9x1",
                2 => "minecraft:generic_9x2",
                3 => "minecraft:generic_9x3",
                4 => "minecraft:generic_9x4",
                5 => "minecraft:generic_9x5",
                _ => "minecraft:generic_9x6",
            },
            Kind::ShulkerBox(_) => "minecraft:shulker_box",
            Kind::Dispenser(_) => "minecraft:generic_3x3",
            Kind::Hopper(_) | Kind::HopperCart(_) => "minecraft:hopper",
            Kind::Brewing(_) => "minecraft:brewing_stand",
            Kind::Furnace { cooking, .. } => match cooking {
                CookingKind::Blasting => "minecraft:blast_furnace",
                CookingKind::Smoking => "minecraft:smoker",
                CookingKind::Smelting | CookingKind::Campfire => "minecraft:furnace",
            },
            Kind::Station { station, .. } => station.menu_type(),
            Kind::Lectern(_) => "minecraft:lectern",
            Kind::Crafter(_) => "minecraft:crafter_3x3",
            Kind::Mount { .. } => return -1,
            Kind::Merchant(_) => "minecraft:merchant",
        };
        registry(MENU_TYPES)
            .and_then(|types| types.id_of(name))
            .expect("menu types come from the registry") as i32
    }

    pub fn slot(self, index: usize) -> (Place, Rule) {
        match self {
            Kind::Inventory => inventory_slot(index),
            Kind::Crafting(_) => match index {
                RESULT_SLOT => (Place::Result, Rule::Result),
                1..10 => (Place::Craft(index - CRAFT_START), Rule::Craft),
                _ => (standard(index - 10), Rule::Plain),
            },
            Kind::Chest { storage, .. } => self.container_slot(index, |slot| storage.place(slot), Rule::Plain),
            Kind::ShulkerBox(pos) => self.container_slot(index, |slot| Place::Block(pos, slot), Rule::Shulker),
            Kind::Dispenser(pos) | Kind::Hopper(pos) => self.container_slot(index, |slot| Place::Block(pos, slot), Rule::Plain),
            Kind::HopperCart(id) => self.container_slot(index, |slot| Place::Entity(id, slot), Rule::Plain),
            Kind::Brewing(pos) => {
                let rule = match index {
                    0..BOTTLE_SLOTS => Rule::Potion,
                    REAGENT_SLOT => Rule::Reagent,
                    _ => Rule::BrewingFuel,
                };
                self.container_slot(index, |slot| Place::Block(pos, slot), rule)
            }
            Kind::Furnace { pos, .. } => {
                let rule = match index {
                    1 => Rule::Fuel,
                    2 => Rule::FurnaceResult,
                    _ => Rule::Plain,
                };
                self.container_slot(index, |slot| Place::Block(pos, slot), rule)
            }
            Kind::Station { station, .. } => match index {
                _ if index < station.inputs() => (Place::Craft(index), Rule::Input(station, index)),
                _ if index < self.container_size() => (Place::Result, Rule::Product(station)),
                _ => (standard(index - self.container_size()), Rule::Plain),
            },
            Kind::Lectern(pos) => (Place::Block(pos, index), Rule::Lectern),
            Kind::Crafter(pos) => match index {
                0..CRAFTER_SIZE => (Place::Block(pos, index), Rule::CrafterGrid(index)),
                _ if index < CRAFTER_SIZE + STANDARD_SLOTS => (standard(index - CRAFTER_SIZE), Rule::Plain),
                _ => (Place::Result, Rule::Preview),
            },
            Kind::Mount { id, .. } => match MOUNT_GEAR.get(index) {
                Some(&slot) => (Place::Gear(id, slot), Rule::Gear(slot)),
                None => self.container_slot(index, |slot| Place::Entity(id, slot), Rule::Plain),
            },
            Kind::Merchant(_) => match index {
                0..MERCHANT_PAYMENTS => (Place::Craft(index), Rule::Payment),
                MERCHANT_PAYMENTS => (Place::Result, Rule::Trade),
                _ => (standard(index - self.container_size()), Rule::Plain),
            },
        }
    }

    fn container_slot(self, index: usize, place: impl Fn(usize) -> Place, rule: Rule) -> (Place, Rule) {
        let size = self.container_size();
        if index < size {
            (place(index), rule)
        } else {
            (standard(index - size), Rule::Plain)
        }
    }
}

pub fn gear_index(slot: EquipmentSlot) -> usize {
    MOUNT_GEAR.iter().position(|&gear| gear == slot).expect("only mount gear slots have a gear index")
}

fn inventory_slot(index: usize) -> (Place, Rule) {
    match index {
        RESULT_SLOT => (Place::Result, Rule::Result),
        CRAFT_START..ARMOR_START => (Place::Craft(index - CRAFT_START), Rule::Craft),
        ARMOR_START..ARMOR_END => (
            Place::Inventory(HEAD_CONTAINER_SLOT - (index - ARMOR_START)),
            Rule::Armor(ARMOR[index - ARMOR_START]),
        ),
        MAIN_START..MAIN_END => (Place::Inventory(index), Rule::Plain),
        HOTBAR_START..HOTBAR_END => (Place::Inventory(index - HOTBAR_START), Rule::Plain),
        _ => (Place::Inventory(OFFHAND_CONTAINER_SLOT), Rule::Offhand),
    }
}
