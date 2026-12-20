use calcite_random::RandomSource;

use super::entities::Entity;
use super::entities::mob::equine::{columns, mount_alive, mount_items, set_mount_gear, set_mount_items};
use super::entities::{game_event, mob};
use super::play::{GearChange, MountScreen, Scores};
use super::{Game, Listener};
use crate::messages::ConnectionId;
use crate::world::containers::{EntityChest, MountFacts};

const EQUIP: &str = "minecraft:equip";
const UNEQUIP: &str = "minecraft:unequip";

fn mount_facts(entity: &Entity) -> Option<MountFacts> {
    mob::equine::mount_facts(entity).or_else(|| mob::nautilus::mount_facts(entity))
}

fn opens_inventory(entity: &Entity, rider: i32) -> bool {
    if mob::nautilus::is_nautilus(entity) {
        return mob::nautilus::opens_inventory(entity, rider);
    }
    let camel = mob::equine::equine(entity).is_some_and(|equine| equine.breed.camel());
    let carries_other = !camel && !entity.passengers.is_empty() && !entity.passengers.contains(&rider);
    !carries_other && mob::equine::is_tamed(entity)
}

impl Game {
    pub(super) fn open_mount_inventory(&mut self, level: usize, id: i32, origin: ConnectionId) {
        let Some(rider) = self.player(origin).map(|player| player.entity_id()) else {
            return;
        };
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        if !opens_inventory(entity, rider) {
            return;
        }
        let Some(mount) = mount_facts(entity) else {
            return;
        };
        let search_rank = self.entities[level].search_rank(entity);
        let chest = EntityChest { items: mount_items(entity), bounds: entity.bounding_box(), position: entity.body.position, removed: !mount_alive(entity), loot: None, mount: Some(mount), search_rank };
        self.shared.world.levels[level].lend_entity_chest(id, chest);
        let title = entity.display_name(self.scoreboard.team_of(&calcite_java::uuid::uuid_to_string(entity.uuid)));
        let screen = MountScreen { id, columns: columns(entity), inventory: mount.inventory, title };
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.open_mount(&screen, &peer.commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
    }

    pub(super) fn refresh_lent_mount(&mut self, level: usize, id: i32) -> bool {
        let Some(entity) = self.entities[level].get(id) else {
            if let Some(chest) = self.shared.world.levels[level].entity_chest_mut(id).filter(|chest| chest.mount.is_some()) {
                chest.removed = true;
                return true;
            }
            return false;
        };
        let Some(mount) = mount_facts(entity) else {
            return false;
        };
        let (items, bounds, position, removed) = (mount_items(entity), entity.bounding_box(), entity.body.position, !mount_alive(entity));
        let Some(chest) = self.shared.world.levels[level].entity_chest_mut(id).filter(|chest| chest.mount.is_some()) else {
            return false;
        };
        chest.items = items;
        (chest.bounds, chest.position, chest.mount) = (bounds, position, Some(mount));
        chest.removed = chest.removed || removed;
        true
    }

    pub(super) fn refresh_viewed_mount(&mut self, origin: ConnectionId) {
        if let Some((level, id)) = self.player(origin).and_then(|player| Some((player.level_index(), player.open_mount_id()?))) {
            self.refresh_lent_mount(level, id);
        }
    }

    pub(super) fn sync_viewed_mount(&mut self, origin: ConnectionId) {
        let Some((level, id)) = self.player(origin).and_then(|player| Some((player.level_index(), player.open_mount_id()?))) else {
            return;
        };
        let Some(chest) = self.shared.world.levels[level].entity_chest(id).filter(|chest| chest.mount.is_some()) else {
            return;
        };
        let (items, lent) = (chest.items.clone(), chest.mount.map(|mount| mount.inventory));
        if let Some(entity) = self.entities[level].get_mut(id)
            && mount_facts(entity).map(|mount| mount.inventory) == lent
        {
            set_mount_items(entity, &items);
        }
    }

    pub(super) fn apply_mount_gear(&mut self, origin: ConnectionId, changes: Vec<GearChange>) {
        let Some(level) = self.player(origin).map(|player| player.level_index()) else {
            return;
        };
        for change in changes {
            match change {
                GearChange::Equipped { id, sounded, equipped } => {
                    let Some(entity) = self.entities[level].get_mut(id) else {
                        continue;
                    };
                    if sounded {
                        entity.random.next_long();
                    }
                    let (position, effect) = (entity.body.position, game_event(entity, if equipped { EQUIP } else { UNEQUIP }));
                    self.apply_entity_effects(level, id, position, vec![effect]);
                }
                GearChange::Set { id, slot, stack } => {
                    let Some(entity) = self.entities[level].get_mut(id) else {
                        continue;
                    };
                    set_mount_gear(entity, slot, stack);
                }
            }
        }
    }
}
