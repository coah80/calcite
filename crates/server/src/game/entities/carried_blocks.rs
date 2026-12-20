use calcite_data::BlockState;
use calcite_loot::EntityParams;
use calcite_worldgen::feature::LevelReader;

use super::default_stack;
use super::mob::{self, enchant_with_provider};
use crate::game::Game;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::drops::LootBreaker;
use crate::world::game_events::{BLOCK_DESTROY, Context};
use crate::world::interaction::can_survive;

const BEDROCK: &str = "minecraft:bedrock";
const FAKE_TOOL: &str = "minecraft:diamond_axe";
const LOOT_PROVIDER: &str = "minecraft:enderman_loot_drop";

fn can_place(level: &Level, block: [i32; 3], carried: BlockState) -> bool {
    let [x, y, z] = block;
    let below = level.block([x, y - 1, z]);
    level.block(block).is_air()
        && !below.is_air()
        && below.block().name() != BEDROCK
        && level.collision_shape_full_block(below, [x, y - 1, z])
        && can_survive(level, carried, block).unwrap_or(false)
}

fn unit_cube([x, y, z]: [i32; 3]) -> Aabb {
    let min = [f64::from(x), f64::from(y), f64::from(z)];
    Aabb::new(min, [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0])
}

impl Game {
    pub(super) fn take_carried_block(&mut self, level: usize, id: i32, block: [i32; 3], state: BlockState) {
        if self.cancel_entity_change(level, id, block, BlockState::AIR) { return; }
        if let Some(entity) = self.entities[level].get_mut(id) {
            mob::set_carried_block(&mut entity.data, Some(state.block().default_state()));
        }
        let source = self.entities[level].get(id).map(super::vibration_source);
        let world = &mut self.shared.world.levels[level];
        world.remove_block(block);
        world.block_game_event(BLOCK_DESTROY, block, Context::of(source, Some(state)));
        self.send_level_events(level);
    }

    pub(super) fn leave_carried_block(&mut self, level: usize, id: i32, block: [i32; 3]) {
        let Some(carried) = self.entities[level].get(id).and_then(|entity| mob::carried_block(&entity.data)) else {
            return;
        };
        let updated = self.shared.world.levels[level].update_from_neighbour_shapes_ticking(carried, block);
        let area = unit_cube(block);
        let crowded = self.entities[level].search(&area).into_iter().any(|other| other != id)
            || self.player_marks(level).iter().any(|mark| !mark.spectator && mark.area.intersects(&area));
        if crowded || !can_place(&self.shared.world.levels[level], block, updated) {
            self.send_level_events(level);
            return;
        }
        if !self.place_block_by_mob(level, id, block, updated) { return; }
        if let Some(entity) = self.entities[level].get_mut(id) {
            mob::set_carried_block(&mut entity.data, None);
        }
    }

    pub(super) fn drop_carried_block(&mut self, level: usize, id: i32, state: BlockState) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let origin = entity.body.position;
        let special = calcite_world::special_multiplier(self.shared.world.effective_difficulty(level, entity.body.block_position()));
        let mut tool = default_stack(FAKE_TOOL).expect("vanilla has diamond axes");
        enchant_with_provider(&mut tool, LOOT_PROVIDER, &mut entity.random, special);
        let mut this = mob::loot_facts(entity, &self.shared.world.levels[level]);
        self.complete_own_facts(level, id, &mut this);
        let params = EntityParams { this, ..EntityParams::default() };
        let drops = self.shared.world.levels[level].block_loot_at(state, origin, &tool, LootBreaker::Known(&params));
        for stack in drops {
            self.spawn_at_location(level, stack, origin);
        }
    }
}
