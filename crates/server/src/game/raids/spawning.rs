use calcite_data::entity_type_id;
use calcite_java::mth;
use calcite_protocol::play::{self, Sound};
use calcite_random::RandomSource;
use calcite_world::HeightmapKind;

use super::super::Game;
use super::super::entities::{create_entity, mob};
use super::super::sounds::NEUTRAL;
use super::super::spawning::{is_spawn_position_ok, is_village};
use crate::world::raids::{Member, RaiderType, bonus_spawns, hard_groups, normal_groups};

const RAVAGER: &str = "minecraft:ravager";
const PILLAGER: &str = "minecraft:pillager";
const EVOKER: &str = "minecraft:evoker";
const VINDICATOR: &str = "minecraft:vindicator";
const SNOW: &str = "minecraft:snow";
const HORN: &str = "minecraft:event.raid.horn";
const TICKS_PER_SECOND: i32 = 20;
const DISTANCE_PER_SECOND: f32 = 0.22;
const DISTANCE_OFFSET: f32 = 0.24;
const RING: f32 = 32.0;
const ANGLE_STEPS: f32 = 8.0;
const JITTER: i32 = 3;
const MAX_HEIGHT_GAP: i32 = 96;
const VILLAGE_ALLOWED_SECONDS: i32 = 7;
const LOADED_MARGIN: i32 = 10;
const HORN_DISTANCE: f64 = 13.0;
const HORN_RANGE: f64 = 64.0;
const HORN_VOLUME: f32 = 64.0;
const HORN_PITCH: f32 = 1.0;
const BLOCK_CENTER: f64 = 0.5;

impl Game {
    pub(super) fn find_raid_spawn(&mut self, level: usize, id: i32, tries: i32) -> Option<[i32; 3]> {
        let (center, cooldown) = {
            let raid = self.raid_state(level, id);
            (raid.center, raid.cooldown_ticks)
        };
        let seconds = cooldown / TICKS_PER_SECOND;
        let how_far = DISTANCE_PER_SECOND * seconds as f32 - DISTANCE_OFFSET;
        let ravager = entity_type_id(RAVAGER).expect("vanilla has ravagers");
        let start = self.with_raid(level, id, |raid, _| raid.random.next_float() * std::f32::consts::TAU);
        for i in 0..tries {
            let angle = start + std::f32::consts::PI * i as f32 / ANGLE_STEPS;
            let step = mth::floor(f64::from(how_far));
            let (jitter_x, jitter_z) = self.with_raid(level, id, |raid, _| {
                let x = raid.random.next_int_bounded(JITTER);
                (x, raid.random.next_int_bounded(JITTER))
            });
            let x = center[0] + mth::floor(f64::from(mth::cos(f64::from(angle)) * RING * how_far)) + jitter_x * step;
            let z = center[2] + mth::floor(f64::from(mth::sin(f64::from(angle)) * RING * how_far)) + jitter_z * step;
            let at = &self.shared.world.levels[level];
            let y = at.height(HeightmapKind::WorldSurface, x, z);
            if (y - center[1]).abs() > MAX_HEIGHT_GAP {
                continue;
            }
            let pos = [x, y, z];
            if is_village(at, pos) && seconds > VILLAGE_ALLOWED_SECONDS {
                continue;
            }
            let loaded = at.has_columns_at([x - LOADED_MARGIN, z - LOADED_MARGIN], [x + LOADED_MARGIN, z + LOADED_MARGIN]);
            let snowy = at.block([x, y - 1, z]).block().name() == SNOW && at.block(pos).is_air();
            if loaded && at.chunk_map.can_position_tick((x >> 4, z >> 4)) && (is_spawn_position_ok(at, ravager, pos) || snowy) {
                return Some(pos);
            }
        }
        None
    }

    pub(super) fn spawn_raid_group(&mut self, level: usize, id: i32, pos: [i32; 3]) {
        let mut leader_set = false;
        let difficulty = self.shared.difficulty();
        let (group, bonus) = self.with_raid(level, id, |raid, _| {
            raid.total_health = 0.0;
            (raid.groups_spawned + 1, raid.should_spawn_bonus_group())
        });
        for kind in RaiderType::VALUES {
            let count = self.with_raid(level, id, |raid, _| raid.default_spawns(kind, group, bonus) + bonus_spawns(kind, &mut raid.random, group, difficulty, bonus));
            let mut ravagers = 0;
            for _ in 0..count {
                let Some(raider) = self.create_raider(kind.entity()) else {
                    break;
                };
                let mut raider = raider;
                if !leader_set && mob::raider_of(&raider).is_some_and(mob::Raider::can_be_leader) {
                    mob::make_raid_leader(&mut raider);
                    self.with_raid(level, id, |raid, _| raid.set_leader(group, raider.id));
                    leader_set = true;
                }
                let ravager = raider.id;
                self.spawn_raider(level, id, group, raider, pos);
                if kind != RaiderType::Ravager {
                    continue;
                }
                let rider = if group == normal_groups() {
                    Some(PILLAGER)
                } else if group >= hard_groups() {
                    Some(if ravagers == 0 { EVOKER } else { VINDICATOR })
                } else {
                    None
                };
                ravagers += 1;
                if let Some(rider) = rider.and_then(|name| self.create_raider(name)) {
                    let rider_id = rider.id;
                    self.spawn_raider(level, id, group, rider, pos);
                    if let Some(entity) = self.entities[level].get_mut(rider_id) {
                        let [x, y, z] = pos.map(f64::from);
                        entity.body.rotation = [0.0, 0.0];
                        entity.snap_to([x + BLOCK_CENTER, y, z + BLOCK_CENTER]);
                    }
                    self.entities[level].start_riding(rider_id, ravager);
                }
            }
        }
        self.with_raid(level, id, |raid, out| {
            raid.wave_spawn_pos = None;
            raid.groups_spawned += 1;
            raid.update_bar(out);
        });
        self.shared.world.levels[level].raids.set_dirty();
    }

    fn create_raider(&mut self, name: &str) -> Option<crate::game::entities::Entity> {
        let kind = entity_type_id(name)?;
        create_entity(kind, self.shared.next_entity_id())
    }

    fn spawn_raider(&mut self, level: usize, id: i32, group: i32, mut raider: crate::game::entities::Entity, pos: [i32; 3]) {
        let member = Member { id: raider.id, uuid: raider.uuid, health: mob::health(&raider.data) };
        self.refresh_raid_health(level, id);
        self.with_raid(level, id, |raid, out| {
            raid.add_member(group, member, true);
            raid.update_bar(out);
        });
        self.shared.world.levels[level].raids.set_dirty();
        mob::join_raid(&mut raider, id, group);
        let [x, y, z] = pos.map(f64::from);
        raider.body.set_position([x + BLOCK_CENTER, y + 1.0, z + BLOCK_CENTER]);
        mob::finalize_spawn(&mut raider, &mut self.shared.world, level, mob::SpawnReason::Event, &mut mob::NoHost);
        let raid = self.raid_state(level, id);
        let special = calcite_world::special_multiplier(self.shared.world.effective_difficulty(level, raider.body.block_position()));
        let buffs = mob::RaidBuffs { wave: group, enchant_odds: raid.enchant_odds(), special };
        mob::apply_raid_buffs(&mut raider, &buffs);
        raider.body.on_ground = true;
        self.spawn_with_reason(level, raider, "RAID");
    }

    pub(super) fn play_raid_horn(&mut self, level: usize, id: i32, origin: [i32; 3]) {
        let seed = self.with_raid(level, id, |raid, _| raid.random.next_long());
        let viewers: Vec<_> = self.raid_state(level, id).bar.viewers().iter().map(|viewer| viewer.connection).collect();
        let [ox, _, oz] = origin.map(|axis| f64::from(axis) + BLOCK_CENTER);
        let event = mob::sound_id(HORN) as i32;
        let mut sent = Vec::new();
        for (connection, player) in self.in_game().filter(|(_, player)| player.level_index() == level) {
            let [px, py, pz] = player.position();
            let distance = ((ox - px) * (ox - px) + (oz - pz) * (oz - pz)).sqrt();
            let x = px + HORN_DISTANCE / distance * (ox - px);
            let z = pz + HORN_DISTANCE / distance * (oz - pz);
            if distance <= HORN_RANGE || viewers.contains(&connection) {
                let sound = Sound { source: NEUTRAL, position: [x, py, z], volume: HORN_VOLUME, pitch: HORN_PITCH, seed };
                sent.push((connection, play::sound(event, &sound)));
            }
        }
        self.deliver_boss_bar_packets(sent);
    }
}
