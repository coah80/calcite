use crate::outbox::Outbox;
use calcite_data::UseRule;
use calcite_data::attribute_ids::BLOCK_INTERACTION_RANGE;
use calcite_items::ItemStack;
use calcite_nbt::Tag;
use calcite_protocol::play::{self, Sound};


use super::super::chatting::Followup;
use super::super::interaction::{block_within_reach, within};
use super::super::scores::Scores;
use super::super::sight::Signal;
use super::super::{PlayListener, SPECTATOR};
use super::layout::{Kind, Storage};
use super::{Acting, Menu};
use crate::game::sounds::range;
use crate::game::{Shared, send};
use crate::world::Level;
use crate::world::block_entities::has_book;
use crate::world::blocks::Pos;
use crate::world::containers::{ContainerUser, Opening, UserKind};
use crate::world::interaction::SOUND_SOURCE_BLOCKS;

const STILL_VALID_BUFFER: f64 = 4.0;

fn still_there(level: &Level, storage: Storage, pos: Pos) -> bool {
    level.block(pos);
    match storage {
        Storage::Ender(_) => level.opening(pos) == Some(Opening::EnderChest),
        _ => level.container_items(pos).is_some(),
    }
}

fn blocks_still_valid(level: &Level, (kind, owners): (Kind, &[(Pos, u64)]), near: impl Fn(Pos) -> bool) -> bool {
    !super::replaced(level, owners, None) && match kind {
        Kind::Inventory | Kind::HopperCart(_) | Kind::Mount { .. } | Kind::Merchant(_) => true,
        Kind::Crafting(pos) => level.block(pos).block().use_rule() == UseRule::CraftingTable && near(pos),
        Kind::Chest { storage, .. } => storage.positions().into_iter().all(|pos| still_there(level, storage, pos) && near(pos)),
        Kind::Station { pos, station } => level.block(pos).block().use_rule() == station.use_rule() && near(pos),
        Kind::ShulkerBox(pos) | Kind::Dispenser(pos) | Kind::Hopper(pos) | Kind::Brewing(pos) | Kind::Furnace { pos, .. } | Kind::Crafter(pos) => {
            level.block(pos);
            level.container_items(pos).is_some() && near(pos)
        }
        Kind::Lectern(pos) => {
            level.block(pos);
            level.lectern(pos).is_some_and(|lectern| has_book(lectern.book.as_ref())) && near(pos)
        }
    }
}

impl Kind {
    pub fn entity_chest(self) -> Option<i32> {
        match self {
            Kind::Chest { storage: Storage::Entity(id), .. } | Kind::HopperCart(id) | Kind::Mount { id, .. } => Some(id),
            _ => None,
        }
    }

    fn chest_entity(self) -> Option<i32> {
        match self {
            Kind::Chest { storage: Storage::Entity(id), .. } => Some(id),
            _ => None,
        }
    }

    fn owner_positions(self) -> Vec<Pos> {
        match self {
            Kind::Chest { storage, .. } => storage.positions(),
            Kind::ShulkerBox(pos) | Kind::Dispenser(pos) | Kind::Hopper(pos) | Kind::Brewing(pos) | Kind::Furnace { pos, .. } | Kind::Crafter(pos) | Kind::Lectern(pos) => vec![pos],
            Kind::Inventory | Kind::Crafting(_) | Kind::Station { .. } | Kind::HopperCart(_) | Kind::Mount { .. } | Kind::Merchant(_) => Vec::new(),
        }
    }

    fn opened_positions(self) -> Vec<Pos> {
        match self {
            Kind::Inventory | Kind::Crafting(_) | Kind::Furnace { .. } | Kind::Brewing(_) | Kind::Station { .. } | Kind::Lectern(_) | Kind::Crafter(_) | Kind::HopperCart(_) | Kind::Mount { .. } | Kind::Merchant(_) => Vec::new(),
            Kind::Chest { storage, .. } => storage.positions(),
            Kind::ShulkerBox(pos) | Kind::Dispenser(pos) | Kind::Hopper(pos) => vec![pos],
        }
    }
}

impl PlayListener {
    pub(in super::super) fn menu_still_valid(&self, shared: &mut Shared) -> bool {
        if !self.menus.active().contents.plugin.is_empty(){return true;}
        let (kind, owners) = (self.menus.active().kind, &self.menus.active().owners);
        if let Kind::Chest { storage: Storage::Entity(id), .. } | Kind::HopperCart(id) = kind {
            return self.chest_vehicle_still_valid(shared, id);
        }
        if let Kind::Mount { id, inventory, .. } = kind {
            return self.mount_still_valid(shared, id, inventory);
        }
        if let Kind::Merchant(id) = kind {
            let eye = self.eye_position(shared, true);
            return self.merchant_still_valid(&shared.world.levels[self.level], eye, id);
        }
        let eye = self.eye_position(shared, true);
        let reach = self.attributes.value(BLOCK_INTERACTION_RANGE) + STILL_VALID_BUFFER;
        let level = self.level;
        shared.world.reading_loaded(level, |world| blocks_still_valid(&world.levels[level], (kind, owners), |pos| block_within_reach(eye, reach, pos)))
    }

    fn chest_vehicle_still_valid(&self, shared: &Shared, id: i32) -> bool {
        let level = &shared.world.levels[self.level];
        let eye = self.eye_position(shared, true);
        level.entity_chest(id).is_some_and(|chest| !chest.removed && self.within_interaction_range(&chest.bounds, eye, STILL_VALID_BUFFER))
    }

    pub(in super::super) fn open_menu(&mut self, kind: Kind, title: &Tag, acting: &mut Acting) {
        if self.menus.open.is_some() {
            self.close_menu(acting);
        }
        let id = self.menus.next_counter();
        self.open_prepared_menu(Menu::new(id, kind), title, acting);
    }

    pub(super) fn open_prepared_menu(&mut self, mut menu: Menu, title: &Tag, acting: &mut Acting) {
        let kind = menu.kind;
        self.start_open(kind, acting);
        send(acting.commands, play::open_screen(menu.id, kind.menu_type(), title));
        let level = acting.world_level();
        menu.owners = kind.owner_positions().into_iter().filter_map(|pos| level.block_entity(pos).map(|entity| (pos, entity.serial))).collect();
        self.menus.open = Some(menu);
        self.station_opened();
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        self.broadcast_full_menu(acting.commands, acting.shared, board, &mut announcements);
        acting.others.extend(announcements);
    }

    pub(in super::super) fn refuse_menu(&mut self, acting: &mut Acting) {
        if self.menus.open.is_some() {
            self.close_menu(acting);
        }
        self.menus.next_counter();
    }

    pub(in super::super) fn close_menu(&mut self, acting: &mut Acting) {
        send(acting.commands, play::container_close_screen(self.menus.active().id));
        self.do_close_container(acting);
    }

    pub(super) fn stop_open(&mut self, kind: Kind, acting: &mut Acting) {
        if self.game_mode == SPECTATOR {
            return;
        }
        let source = self.vibration_source();
        for pos in kind.opened_positions() {
            acting.world_level_mut().stop_open(pos, source);
        }
        if let Some(id) = kind.chest_entity() {
            acting.world_level_mut().entity_chest_closed(id, source);
        }
        self.play_container_sounds(acting);
    }

    fn start_open(&mut self, kind: Kind, acting: &mut Acting) {
        if self.game_mode == SPECTATOR {
            return;
        }
        let range = self.attributes.value(BLOCK_INTERACTION_RANGE);
        let source = self.vibration_source();
        for pos in kind.opened_positions() {
            acting.world_level_mut().start_open(pos, range, source);
        }
        self.play_container_sounds(acting);
    }

    fn play_container_sounds(&mut self, acting: &mut Acting) {
        for sound in acting.world_level_mut().take_container_sounds() {
            let placed = Sound {
                source: SOUND_SOURCE_BLOCKS,
                position: sound.position,
                volume: sound.volume,
                pitch: sound.pitch,
                seed: sound.seed,
            };
            let packet = play::sound(sound.event as i32, &placed);
            let reach = f64::from(range(sound.volume));
            if within(self.position(), sound.position, reach) {
                send(acting.commands, packet.clone());
            }
            self.signal(Signal::Nearby {
                position: sound.position,
                range: reach,
                packet,
            });
        }
    }

    pub fn leave_menus(&mut self, shared: &mut Shared) -> Vec<ItemStack> {
        let mut leftovers = self.menus.inventory.take_leftovers();
        let Some(mut open) = self.menus.open.take() else {
            return leftovers;
        };
        leftovers.extend(open.take_leftovers());
        if self.game_mode != SPECTATOR {
            let source = self.vibration_source();
            for pos in open.kind.opened_positions() {
                shared.world.levels[self.level].stop_open(pos, source);
            }
            if let Some(id) = open.kind.chest_entity() {
                shared.world.levels[self.level].entity_chest_closed(id, source);
            }
        }
        leftovers
    }

    pub(in super::super) fn close_invalid_menu(
        &mut self,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) {
        if self.menus.open.is_none() || self.menu_still_valid(shared) {
            return;
        }
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.close_menu(&mut acting);
        acting.finish(followups);
    }

    pub fn container_user(&self, shared: &Shared) -> Option<ContainerUser> {
        if self.game_mode == SPECTATOR {
            return None;
        }
        let Some(Kind::Chest { storage, .. }) = self.menus.open_kind() else {
            return None;
        };
        Some(ContainerUser {
            kind: UserKind::Player,
            bounds: self.bounding_box(shared),
            range: self.attributes.value(BLOCK_INTERACTION_RANGE),
            opened: storage.positions(),
        })
    }
}
