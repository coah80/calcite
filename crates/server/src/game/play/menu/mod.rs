mod acting;
mod bundles;
mod click_report;
mod clicks;
pub use clicks::Drag;
mod closing;
mod crafting;
mod dropping;
pub use dropping::PlayerDrop;
mod brewing;
mod furnace;
mod crafter;
mod layout;
mod lectern;
mod merchant;
mod mount;
mod moving;
mod opening;
mod placing;
mod plugins;
pub use plugins::PluginSlot;
mod rules;
mod stations;
mod sync;

use crate::outbox::Outbox;
use std::sync::Arc;

use calcite_data::RecipeData;
use calcite_items::{ItemStack, ItemTest};
use calcite_protocol::Component;
use calcite_protocol::play::{HashedItem, Serverbound};


use super::PlayListener;
use super::inventory::{Inventory, clear_or_count_stack};
use super::throttler::Throttler;
use crate::game::Shared;
use crate::messages::internal_exception;
use crate::world::Level;
use crate::world::blocks::Pos;

pub use acting::{Acting, Drop, GearChange, Outgoing};
pub use layout::{Kind, Storage};
pub use stations::Station;
pub use mount::MountScreen;
pub(in crate::game::play) use click_report::describe as describe_click;
use layout::{ARMOR_START, Place};

pub const INVENTORY_MENU: i32 = 0;
const STATE_MASK: i32 = 32767;
const NO_PLAYLIST_POSITION: i32 = -1;
const COUNTER_WRAP: i32 = 100;

pub struct Menus {
    drop_spam: Throttler,
    counter: i32,
    inventory: Menu,
    open: Option<Menu>,
}

pub struct Menu {
    id: i32,
    kind: Kind,
    contents: Contents,
    last: Vec<Option<ItemStack>>,
    remote: Vec<Remote>,
    remote_carried: Remote,
    remote_data: Vec<i32>,
    state_id: i32,
    quick_craft: QuickCraft,
    suppressed: bool,
    owners: Vec<(Pos, u64)>,
}

#[derive(Default)]
struct Contents {
    plugin: Vec<PluginSlot>,
    craft: Vec<Option<ItemStack>>,
    result: Option<ItemStack>,
    carried: Option<ItemStack>,
    recipe_used: Option<u16>,
    prepare: bool,
    recipe_set: Option<Arc<RecipeData>>,
    remove_count: i32,
    placing: bool,
    station: stations::StationState,
    merchant: merchant::MerchantState,
}

#[derive(Default)]
struct QuickCraft {
    status: i32,
    kind: i32,
    slots: Vec<usize>,
}

enum Remote {
    Stack(Option<ItemStack>),
    Hashed(Option<HashedItem>),
}

pub struct Holders<'a> {
    pub inventory: &'a Inventory,
    pub ender: &'a [Option<ItemStack>],
    pub level: &'a Level,
}

pub fn matches(first: Option<&ItemStack>, second: Option<&ItemStack>) -> bool {
    match (first, second) {
        (None, None) => true,
        (Some(first), Some(second)) => first.count == second.count && first.same_item_same_components(second),
        _ => false,
    }
}

pub fn encoded(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut bytes = Vec::new();
    ItemStack::write_optional(stack, &mut bytes);
    bytes
}

fn present(stack: Option<ItemStack>) -> Option<ItemStack> {
    stack.filter(|stack| !stack.is_empty())
}

fn item<'a>(kind: Kind, contents: &'a Contents, holders: &Holders<'a>, index: usize) -> Option<&'a ItemStack> {
    match kind.slot(index).0 {
        Place::Result => contents.result.as_ref(),
        Place::Plugin(slot) => contents.plugin[slot].item.as_ref(),
        Place::Craft(slot) => contents.craft[slot].as_ref(),
        Place::Inventory(slot) => holders.inventory.get(slot),
        Place::Block(pos, slot) => holders.level.container_items(pos)?.get(slot)?.as_ref(),
        Place::Ender(slot) => holders.ender.get(slot)?.as_ref(),
        Place::Entity(id, slot) => holders.level.entity_chest(id)?.items.get(slot)?.as_ref(),
        Place::Gear(id, slot) => holders.level.entity_chest(id)?.items.get(layout::gear_index(slot))?.as_ref(),
    }
}

fn data(kind: Kind, contents: &Contents, holders: &Holders) -> Vec<i32> {
    match kind {
        Kind::Furnace { pos, .. } => furnace::furnace_data(holders, pos).to_vec(),
        Kind::Brewing(pos) => brewing::brewing_data(holders, pos).to_vec(),
        Kind::Station { pos, station: Station::Beacon } => stations::beacon_data(holders, pos),
        Kind::Lectern(pos) => lectern::lectern_data(holders, pos),
        Kind::Crafter(pos) => crafter::crafter_data(holders, pos),
        Kind::Chest { jukebox: Some((pos, serial)), .. } => holders
            .level
            .block_entity(pos)
            .filter(|entity| entity.serial == serial)
            .and_then(|_| holders.level.jukebox_playlist_position(pos))
            .map(|position| vec![position.unwrap_or(NO_PLAYLIST_POSITION)])
            .unwrap_or_default(),
        Kind::Station { station, .. } => contents.station.data(station),
        _ => Vec::new(),
    }
}

fn replaced(level: &Level, owners: &[(Pos, u64)], at: Option<Pos>) -> bool {
    owners
        .iter()
        .filter(|(pos, _)| at.is_none_or(|at| at == *pos))
        .any(|&(pos, serial)| level.block_entity(pos).is_some_and(|entity| entity.serial != serial))
}

fn gone(kind: Kind, owners: &[(Pos, u64)], holders: &Holders, index: usize) -> bool {
    match kind.slot(index).0 {
        Place::Block(pos, _) if spilled(holders.level, owners, pos) => false,
        Place::Block(pos, _) => holders.level.container_items(pos).is_none() || replaced(holders.level, owners, Some(pos)),
        Place::Entity(id, _) | Place::Gear(id, _) => holders.level.entity_chest(id).is_none(),
        _ => false,
    }
}

fn detached(level: &Level, owners: &[(Pos, u64)]) -> bool {
    owners.iter().any(|&(pos, serial)| level.block_entity(pos).is_none_or(|entity| entity.serial != serial))
}

fn spilled(level: &Level, owners: &[(Pos, u64)], at: Pos) -> bool {
    owners.iter().any(|&(pos, serial)| pos == at && level.was_spilled(pos, serial))
}

fn shown<'a>(kind: Kind, contents: &'a Contents, owners: &[(Pos, u64)], holders: &Holders<'a>, index: usize) -> Option<&'a ItemStack> {
    match kind.slot(index).0 {
        Place::Block(pos, _) if spilled(holders.level, owners, pos) => None,
        _ => item(kind, contents, holders, index),
    }
}

impl Remote {
    fn matches(&mut self, local: Option<&ItemStack>) -> Result<bool, String> {
        match self {
            Remote::Stack(remote) => Ok(matches(remote.as_ref(), local)),
            Remote::Hashed(hashed) => {
                let matched = ItemStack::matches_hashed(local, hashed.as_ref())?;
                if matched {
                    *self = Remote::Stack(local.cloned());
                }
                Ok(matched)
            }
        }
    }

    fn copy(&self) -> Remote {
        match self {
            Remote::Stack(stack) => Remote::Stack(stack.clone()),
            Remote::Hashed(hashed) => Remote::Hashed(hashed.clone()),
        }
    }
}

impl Menu {
    fn new(id: i32, kind: Kind) -> Menu {
        let count = kind.slot_count();
        let grid = kind.input_count();
        Menu {
            id,
            kind,
            contents: Contents {
                craft: vec![None; grid],
                ..Contents::default()
            },
            last: vec![None; count],
            remote: (0..count).map(|_| Remote::Stack(None)).collect(),
            remote_carried: Remote::Stack(None),
            remote_data: vec![0; kind.data_count()],
            state_id: 0,
            quick_craft: QuickCraft::default(),
            suppressed: false,
            owners: Vec::new(),
        }
    }

    fn slot_count(&self) -> usize {
        self.last.len()
    }

    fn reset_quick_craft(&mut self) {
        self.quick_craft.status = 0;
        self.quick_craft.slots.clear();
    }

    fn find_inventory_slot(&self, slot: usize) -> Option<usize> {
        (0..self.slot_count()).find(|&index| self.kind.slot(index).0 == Place::Inventory(slot))
    }

    fn transfer_state(&mut self, other: &Menu) {
        for index in 0..self.slot_count() {
            let Place::Inventory(slot) = self.kind.slot(index).0 else {
                continue;
            };
            if let Some(source) = other.find_inventory_slot(slot) {
                self.last[index] = other.last[source].clone();
                self.remote[index] = other.remote[source].copy();
            }
        }
    }
}

impl Menus {
    pub fn new(inventory: &Inventory, level: &Level) -> Menus {
        let mut menu = Menu::new(INVENTORY_MENU, Kind::Inventory);
        let holders = Holders {
            inventory,
            ender: &[],
            level,
        };
        let slots: Vec<Option<ItemStack>> = (0..menu.slot_count())
            .map(|index| item(menu.kind, &menu.contents, &holders, index).cloned())
            .collect();
        menu.remote = slots.iter().cloned().map(Remote::Stack).collect();
        menu.last = slots;
        Menus {
            drop_spam: Throttler::default(),
            counter: 0,
            inventory: menu,
            open: None,
        }
    }

    fn active(&self) -> &Menu {
        self.open.as_ref().unwrap_or(&self.inventory)
    }

    fn active_mut(&mut self) -> &mut Menu {
        self.open.as_mut().unwrap_or(&mut self.inventory)
    }

    pub fn open_kind(&self) -> Option<Kind> {
        self.open.as_ref().map(|menu| menu.kind)
    }

    pub fn inventory_items(&self) -> Vec<ItemStack> {
        self.inventory.last[ARMOR_START..].iter().flatten().cloned().collect()
    }

    pub fn carried(&self) -> Option<&ItemStack> {
        self.active().contents.carried.as_ref()
    }

    pub fn set_carried(&mut self, carried: Option<ItemStack>) {
        self.active_mut().contents.carried = present(carried);
    }

    pub fn craft_item(&self, index: usize) -> Option<&ItemStack> {
        self.inventory.contents.craft[index].as_ref()
    }

    pub fn set_craft_item(&mut self, index: usize, stack: Option<ItemStack>) {
        self.inventory.contents.craft[index] = present(stack);
    }

    pub fn tick(&mut self) {
        self.drop_spam.tick();
    }

    fn next_counter(&mut self) -> i32 {
        self.counter = self.counter % COUNTER_WRAP + 1;
        self.counter
    }
}

impl PlayListener {
    pub(super) fn handle_menu(&mut self, packet: Serverbound, now: u64, acting: &mut Acting) -> Result<(), Component> {
        match packet {
            Serverbound::ContainerClick(click) => self.container_click(&click, now, acting),
            Serverbound::ContainerClose(_) => self.close_container(acting),
            Serverbound::SetCreativeModeSlot { slot, item } => {
                return self
                    .set_creative_slot(slot, &item, acting)
                    .map_err(|message| internal_exception(&message));
            }
            Serverbound::Action(request) => self.item_action(&request, now, acting),
            Serverbound::PlaceRecipe {
                container,
                display,
                use_max_items,
            } => self.place_recipe(container, display, use_max_items, now, acting),
            Serverbound::ContainerButtonClick { container, button } => self.button_click(container, button, now, acting),
            Serverbound::RenameItem(name) => self.rename_item(&name, acting),
            Serverbound::SelectTrade(index) => self.select_trade(index, acting),
            Serverbound::SetBeacon { primary, secondary } => return self.set_beacon(primary, secondary, acting),
            Serverbound::ContainerSlotStateChanged { slot, container, enabled } => self.crafter_slot_state(slot, container, enabled, acting),
            Serverbound::BundleItemSelected { slot, selected } => {
                if let Ok(index) = usize::try_from(slot)
                    && index < self.menus.active().slot_count()
                    && let Err(thrown) = self.toggle_bundle_in_slot(index, selected, acting)
                {
                    self.fail_packet(&format!("ServerboundSelectBundleItemPacket[slotId={slot}, selectedItemIndex={selected}]"), thrown);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn holders<'a>(&'a self, level: &'a Level) -> Holders<'a> {
        Holders {
            inventory: &self.inventory,
            ender: self.carried.ender_items(),
            level,
        }
    }

    pub fn clear_items(
        &mut self,
        test: &ItemTest,
        counting: bool,
        max: i32,
        commands: &Outbox,
        shared: &Shared,
    ) -> i32 {
        let matches = |stack: &ItemStack| test.matches(stack);
        let mut count = self.inventory.clear_or_count(matches, counting, max);
        for slot in 0..self.menus.inventory.contents.craft.len() {
            let stack = self.menus.inventory.contents.craft[slot].as_mut();
            let removed = clear_or_count_stack(stack, matches, counting, max.wrapping_sub(count));
            let emptied = self.menus.inventory.contents.craft[slot].as_ref().is_some_and(ItemStack::is_empty);
            if removed > 0 && !counting && emptied {
                self.menus.inventory.contents.craft[slot] = None;
                self.crafting_changed(commands, shared);
            }
            count = count.wrapping_add(removed);
        }
        let carried = self.menus.active_mut().contents.carried.as_mut();
        count = count.wrapping_add(clear_or_count_stack(carried, matches, counting, max.wrapping_sub(count)));
        if !counting {
            let menu = self.menus.active_mut();
            menu.contents.carried = present(menu.contents.carried.take());
        }
        count
    }
}
