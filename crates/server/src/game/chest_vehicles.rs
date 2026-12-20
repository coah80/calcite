use calcite_data::game_rule_ids::ENTITY_DROPS;
use calcite_java::uuid::uuid_to_string;

use super::entities::vehicle;
use super::play::{ChestVehicle, Scores};
use super::{Game, Listener};
use crate::messages::ConnectionId;
use crate::world::containers::EntityChest;

const HOPPER_SIZE: usize = 5;

impl Game {
    pub(super) fn open_chest_vehicle(&mut self, level: usize, id: i32, origin: ConnectionId) {
        let spectator = self.player(origin).is_some_and(|player| player.is_spectator());
        if spectator && self.chest_vehicle_looted(level, id) {
            self.refuse_spectated_chest_vehicle(origin);
            return;
        }
        self.lend_chest_vehicle(level, id);
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let loot = vehicle::cargo_mut(entity).and_then(|cargo| cargo.loot.take());
        let team = self.scoreboard.team_of(&uuid_to_string(entity.uuid));
        let title = entity.display_name(team);
        let hopper = vehicle::cargo(entity).is_some_and(|cargo| cargo.items.len() == HOPPER_SIZE);
        let vehicle = ChestVehicle { id, loot, title: &title, hopper };
        let mut others = Vec::new();
        let mut followups = Vec::new();
        let mut source = None;
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.open_chest_vehicle(&vehicle, &peer.commands, &mut self.shared, &mut scores, &mut followups);
            source = Some(player.vibration_source());
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
        if let Some(source) = source.filter(|_| !hopper && !spectator)
            && self.player(origin).is_some_and(|p| p.open_chest_vehicle_id() == Some(id))
        {
            self.shared.world.levels[level].entity_chest_opened(id, source);
            self.anger_nearby_piglins(origin, true);
        }
    }

    fn chest_vehicle_looted(&self, level: usize, id: i32) -> bool {
        let lent = self.shared.world.levels[level].entity_chest(id).is_some_and(|chest| chest.loot.is_some());
        lent || self.entities[level].get(id).and_then(vehicle::cargo).is_some_and(|cargo| cargo.loot.is_some())
    }

    fn refuse_spectated_chest_vehicle(&mut self, origin: ConnectionId) {
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.refuse_spectated_chest_vehicle(&peer.commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
    }

    fn lend_chest_vehicle(&mut self, level: usize, id: i32) {
        if self.shared.world.levels[level].entity_chest(id).is_some() {
            return;
        }
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let Some(cargo) = vehicle::cargo(entity) else {
            return;
        };
        let search_rank = self.entities[level].search_rank(entity);
        let chest = EntityChest { items: cargo.items.clone(), bounds: entity.bounding_box(), position: entity.body.position, removed: entity.removed, loot: None, mount: None, search_rank };
        self.shared.world.levels[level].lend_entity_chest(id, chest);
    }

    pub(super) fn lend_container_entities(&mut self, level: usize) -> Vec<i32> {
        let ids: Vec<i32> = self.entities[level].of_kinds(vehicle::is_vehicle).filter(|entity| vehicle::cargo(entity).is_some()).map(|entity| entity.id).collect();
        self.lend_containers(level, ids)
    }

    pub(super) fn lend_containers(&mut self, level: usize, ids: Vec<i32>) -> Vec<i32> {
        let world_level = &mut self.shared.world.levels[level];
        let mut lent = Vec::new();
        for id in ids {
            let Some(search_rank) = self.entities[level].get(id).map(|entity| self.entities[level].search_rank(entity)) else {
                continue;
            };
            let Some(entity) = self.entities[level].get_mut(id).filter(|entity| !entity.removed) else {
                continue;
            };
            if world_level.entity_chest(id).is_some() {
                continue;
            }
            let (bounds, position) = (entity.bounding_box(), entity.body.position);
            let Some(cargo) = vehicle::cargo_mut(entity) else {
                continue;
            };
            let chest = EntityChest { items: std::mem::take(&mut cargo.items), bounds, position, removed: false, loot: cargo.loot.take(), mount: None, search_rank };
            world_level.lend_entity_chest(id, chest);
            lent.push(id);
        }
        lent
    }

    pub(super) fn return_container_entities(&mut self, level: usize, lent: Vec<i32>) {
        for id in lent {
            let Some(chest) = self.shared.world.levels[level].take_entity_chest(id) else {
                continue;
            };
            if let Some(cargo) = self.chest_vehicle_cargo(level, id) {
                cargo.items = chest.items;
                cargo.loot = chest.loot;
            }
        }
    }

    pub(super) fn refresh_chest_vehicles(&mut self, level: usize) {
        for id in self.shared.world.levels[level].lent_entity_chests() {
            let viewed = self.in_game().any(|(_, player)| player.level_index() == level && player.open_chest_vehicle_id() == Some(id));
            if !viewed {
                self.return_chest_vehicle(level, id);
                continue;
            }
            if self.refresh_lent_mount(level, id) {
                continue;
            }
            let entity = self.entities[level].get(id);
            let place = entity.map(|entity| (entity.bounding_box(), entity.body.position, entity.removed));
            if let Some(chest) = self.shared.world.levels[level].entity_chest_mut(id) {
                match place {
                    Some((bounds, position, removed)) => (chest.bounds, chest.position, chest.removed) = (bounds, position, chest.removed || removed),
                    None => chest.removed = true,
                }
            }
        }
    }

    fn return_chest_vehicle(&mut self, level: usize, id: i32) {
        let Some(chest) = self.shared.world.levels[level].take_entity_chest(id) else {
            return;
        };
        if let Some(cargo) = self.chest_vehicle_cargo(level, id) {
            cargo.items = chest.items;
        }
    }

    pub(super) fn sync_viewed_chest(&mut self, origin: ConnectionId) {
        let Some((level, id)) = self.player(origin).and_then(|player| Some((player.level_index(), player.open_chest_vehicle_id()?))) else {
            return;
        };
        let Some(items) = self.shared.world.levels[level].entity_chest(id).map(|chest| chest.items.clone()) else {
            return;
        };
        if let Some(cargo) = self.chest_vehicle_cargo(level, id) {
            cargo.items = items;
        }
    }

    pub(in crate::game) fn spill_chest_vehicle(&mut self, level: usize, id: i32, position: [f64; 3]) {
        let Some(cargo) = self.chest_vehicle_cargo(level, id) else {
            return;
        };
        let loot = cargo.loot.take();
        let mut items = cargo.take_items();
        let drops = self.shared.world.rules.boolean(ENTITY_DROPS);
        let world_level = &mut self.shared.world.levels[level];
        if let Some(chest) = world_level.entity_chest_mut(id) {
            items = std::mem::replace(&mut chest.items, vec![None; items.len()]);
            chest.removed = true;
        }
        if !drops {
            return;
        }
        if let Some(loot) = loot {
            world_level.fill_with_loot(&loot, &mut items, position, None);
        }
        for stack in items.into_iter().flatten().filter(|stack| !stack.is_empty()) {
            world_level.spill_at(position, stack);
        }
    }

    pub(in crate::game) fn unpack_chest_vehicle(&mut self, level: usize, id: i32) -> bool {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return false;
        };
        let position = entity.body.position;
        let Some(cargo) = vehicle::cargo_mut(entity) else {
            return false;
        };
        let Some(loot) = cargo.loot.take() else {
            return false;
        };
        self.shared.world.levels[level].fill_with_loot(&loot, &mut cargo.items, position, None);
        true
    }

    pub(in crate::game) fn apply_cargo_unpacks(&mut self, level: usize) -> bool {
        let unpacks = self.shared.world.levels[level].take_cargo_unpacks();
        for (id, items) in &unpacks {
            if let Some(cargo) = self.chest_vehicle_cargo(level, *id) {
                cargo.loot = None;
                cargo.items = items.clone();
            }
        }
        !unpacks.is_empty()
    }

    fn chest_vehicle_cargo(&mut self, level: usize, id: i32) -> Option<&mut vehicle::Cargo> {
        vehicle::cargo_mut(self.entities[level].get_mut(id)?)
    }
}
