use std::f32::consts::TAU;

use calcite_data::entity_type_id;
use calcite_java::mth;
use calcite_random::RandomSource;
use calcite_world::HeightmapKind;

use super::custom::{Watcher, is_village};
use super::rules::{in_biome_tag, monster};
use super::tuning::tuning;
use crate::game::Game;
use crate::game::clocks::is_at_time_marker;
use crate::game::entities::create_entity;
use crate::game::entities::mob::SpawnReason;
use crate::world::Level;

const FULL_TURN_DEGREES: f32 = 360.0;

#[derive(Default)]
pub struct VillageSiege {
    tonight: bool,
    set_up: bool,
    zombies: i32,
    next_spawn: i32,
    center: [i32; 3],
}

fn find_spawn_spot(level: &mut Level, zombie: usize, [x, _, z]: [i32; 3]) -> Option<[f64; 3]> {
    let custom = &tuning().custom;
    let half = custom.siege_spot_spread / 2;
    for _ in 0..custom.siege_spot_attempts {
        let x = x + level.random.next_int_bounded(custom.siege_spot_spread) - half;
        let z = z + level.random.next_int_bounded(custom.siege_spot_spread) - half;
        let spot = [x, level.height(HeightmapKind::WorldSurface, x, z), z];
        if is_village(level, spot) && monster(level, (false, false), zombie, spot) {
            return Some([f64::from(x) + 0.5, f64::from(spot[1]), f64::from(z) + 0.5]);
        }
    }
    None
}

fn siege_center(level: &Level, watchers: &[Watcher]) -> Option<[i32; 3]> {
    let excluded = &tuning().custom.siege_excluded_biomes;
    watchers
        .iter()
        .filter(|watcher| !watcher.spectator)
        .map(|watcher| watcher.block)
        .find(|&center| is_village(level, center) && !in_biome_tag(level, excluded, center))
}

fn around(center: [i32; 3], angle: f32) -> [i32; 3] {
    let radius = tuning().custom.siege_radius;
    let x = (mth::cos(f64::from(angle)) * radius).floor() as i32;
    let z = (mth::sin(f64::from(angle)) * radius).floor() as i32;
    [center[0] + x, center[1], center[2] + z]
}

impl Game {
    pub(super) fn tick_siege(&mut self, level: usize, watchers: &[Watcher]) {
        let custom = &tuning().custom;
        let here = &self.shared.world.levels[level];
        if here.is_bright_outside() || !here.spawn_enemies {
            let siege = &mut self.custom_spawners.siege;
            siege.tonight = false;
            siege.set_up = false;
            return;
        }
        if self.siege_rolls(level) {
            self.custom_spawners.siege.tonight = self.shared.world.levels[level].random.next_int_bounded(custom.siege_one_in) == 0;
        }
        if !self.custom_spawners.siege.tonight {
            return;
        }
        if !self.custom_spawners.siege.set_up {
            if !self.set_up_siege(level, watchers) {
                return;
            }
            self.custom_spawners.siege.set_up = true;
        }
        let siege = &mut self.custom_spawners.siege;
        if siege.next_spawn > 0 {
            siege.next_spawn -= 1;
            return;
        }
        siege.next_spawn = custom.siege_spawn_delay;
        if siege.zombies <= 0 {
            siege.tonight = false;
            return;
        }
        self.spawn_siege_zombie(level);
        self.custom_spawners.siege.zombies -= 1;
    }

    fn siege_rolls(&self, level: usize) -> bool {
        let world = &self.shared.world;
        let clock = world.levels[level].dimension_type.default_clock.and_then(|name| world.clocks.id_of(name));
        clock.is_some_and(|clock| is_at_time_marker(&world.clocks, clock, &tuning().custom.siege_marker))
    }

    fn set_up_siege(&mut self, level: usize, watchers: &[Watcher]) -> bool {
        let custom = &tuning().custom;
        let here = &mut self.shared.world.levels[level];
        let Some(center) = siege_center(here, watchers) else {
            return false;
        };
        let Some(zombie) = entity_type_id(&custom.siege_zombie) else {
            return true;
        };
        let siege = &mut self.custom_spawners.siege;
        for _ in 0..custom.siege_setup_attempts {
            siege.center = around(center, here.random.next_float() * TAU);
            if find_spawn_spot(here, zombie, siege.center).is_some() {
                siege.next_spawn = 0;
                siege.zombies = custom.siege_zombies;
                break;
            }
        }
        true
    }

    fn spawn_siege_zombie(&mut self, level: usize) {
        let Some(zombie) = entity_type_id(&tuning().custom.siege_zombie) else {
            return;
        };
        let center = self.custom_spawners.siege.center;
        let Some(spot) = find_spawn_spot(&mut self.shared.world.levels[level], zombie, center) else {
            return;
        };
        let Some(mut entity) = create_entity(zombie, self.shared.next_entity_id()) else {
            return;
        };
        let rider = self.finalize_hosted(level, &mut entity, SpawnReason::Event);
        entity.body.rotation = [self.shared.world.levels[level].random.next_float() * FULL_TURN_DEGREES, 0.0];
        entity.snap_to(spot);
        self.spawn_with_reason(level, entity, "VILLAGE_INVASION");
        if let Some(rider) = rider {
            self.spawn_with_reason(level, rider, "JOCKEY");
        }
    }
}
