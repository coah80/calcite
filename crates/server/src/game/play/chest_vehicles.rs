use crate::outbox::Outbox;
use calcite_nbt::Tag;

use super::PlayListener;
use super::chatting::Followup;
use super::menu::{Acting, Kind, Storage};
use super::scores::Scores;
use crate::game::Shared;
use crate::world::block_entities::LootTable;

const CHEST_VEHICLE_ROWS: usize = 3;

pub struct ChestVehicle<'a> {
    pub id: i32,
    pub loot: Option<LootTable>,
    pub title: &'a Tag,
    pub hopper: bool,
}

impl PlayListener {
    pub fn open_chest_vehicle(
        &mut self,
        vehicle: &ChestVehicle,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        if let Some(loot) = &vehicle.loot {
            let board = &*acting.scores.board;
            let mut announcements = Vec::new();
            let opener = self.generate_container_loot(&loot.table, acting.commands, acting.shared, board, &mut announcements);
            acting.others.extend(announcements);
            acting.world_level_mut().fill_entity_chest(vehicle.id, loot, Some(&opener));
        }
        let kind = if vehicle.hopper { Kind::HopperCart(vehicle.id) } else { Kind::Chest { rows: CHEST_VEHICLE_ROWS, storage: Storage::Entity(vehicle.id), jukebox: None } };
        self.open_menu(kind, vehicle.title, None, &mut acting);
        acting.finish(followups);
    }

    pub fn refuse_spectated_chest_vehicle(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.refuse_spectator(&mut acting);
        acting.finish(followups);
    }

    pub fn open_chest_vehicle_id(&self) -> Option<i32> {
        self.menus.open_kind().and_then(Kind::entity_chest)
    }
}
