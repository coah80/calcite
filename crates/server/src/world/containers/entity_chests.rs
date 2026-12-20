use calcite_data::GameEvent;
use calcite_items::ItemStack;
use calcite_loot::EntityParams;
use calcite_random::RandomSource;

use super::super::Level;
use super::super::game_events::{Context, Source};
use super::openers::{CONTAINER_CLOSE, CONTAINER_OPEN};
use crate::physics::Aabb;
use crate::world::block_entities::LootTable;

pub type SearchRank = (i64, i64, usize);

pub struct EntityChest {
    pub items: Vec<Option<ItemStack>>,
    pub bounds: Aabb,
    pub position: [f64; 3],
    pub removed: bool,
    pub loot: Option<LootTable>,
    pub mount: Option<MountFacts>,
    pub search_rank: SearchRank,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MountFacts {
    pub kind: u32,
    pub silent: bool,
    pub first_tick: bool,
    pub saddle_usable: bool,
    pub body_usable: bool,
    pub saddle_sound: u32,
    pub source: i32,
    pub inventory: u32,
}

const SEARCH_HALF: f64 = 0.5;

impl Level {
    pub fn lend_entity_chest(&mut self, id: i32, chest: EntityChest) {
        self.containers.entity_chests.insert(id, chest);
    }

    pub fn entity_chest(&self, id: i32) -> Option<&EntityChest> {
        self.containers.entity_chests.get(&id)
    }

    pub fn entity_chest_mut(&mut self, id: i32) -> Option<&mut EntityChest> {
        self.containers.entity_chests.get_mut(&id)
    }

    pub fn take_entity_chest(&mut self, id: i32) -> Option<EntityChest> {
        self.containers.entity_chests.remove(&id)
    }

    pub fn lent_entity_chests(&self) -> Vec<i32> {
        self.containers.entity_chests.keys().copied().collect()
    }

    pub(in crate::world) fn entity_chest_around(&mut self, [x, y, z]: [f64; 3]) -> Option<i32> {
        let area = Aabb::new([x - SEARCH_HALF, y - SEARCH_HALF, z - SEARCH_HALF], [x + SEARCH_HALF, y + SEARCH_HALF, z + SEARCH_HALF]);
        let mut found: Vec<(SearchRank, i32)> = self
            .containers
            .entity_chests
            .iter()
            .filter(|(_, chest)| !chest.removed && chest.mount.is_none() && chest.bounds.intersects(&area))
            .map(|(id, chest)| (chest.search_rank, *id))
            .collect();
        if found.is_empty() {
            return None;
        }
        found.sort_unstable();
        let pick = self.random.next_int_bounded(found.len() as i32) as usize;
        Some(found[pick].1)
    }

    pub(crate) fn unpack_entity_chest(&mut self, id: i32) {
        if let Some(loot) = self.containers.entity_chests.get_mut(&id).and_then(|chest| chest.loot.take()) {
            self.fill_entity_chest(id, &loot, None);
        }
    }

    pub fn fill_entity_chest(&mut self, id: i32, loot: &LootTable, opener: Option<&EntityParams>) {
        let Some(chest) = self.containers.entity_chests.get_mut(&id) else {
            return;
        };
        let (mut items, origin) = (std::mem::take(&mut chest.items), chest.position);
        self.fill_with_loot(loot, &mut items, origin, opener);
        if let Some(chest) = self.containers.entity_chests.get_mut(&id) {
            chest.items = items;
        }
    }

    pub fn entity_chest_opened(&mut self, id: i32, source: Source) {
        self.entity_chest_event(id, CONTAINER_OPEN, source);
    }

    pub fn entity_chest_closed(&mut self, id: i32, source: Source) {
        self.entity_chest_event(id, CONTAINER_CLOSE, source);
    }

    fn entity_chest_event(&mut self, id: i32, event: &'static str, source: Source) {
        if let Some(position) = self.entity_chest(id).map(|chest| chest.position) {
            self.game_event(GameEvent::named(event), position, Context::of(Some(source), None));
        }
    }
}
