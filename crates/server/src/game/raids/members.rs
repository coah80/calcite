use super::super::Game;
use super::super::entities::Entity;
use super::super::entities::mob;
use super::super::spawning::is_village;
use crate::world::raids::{Member, RAID_REMOVAL_THRESHOLD_SQR, Viewer, dist_sqr};

const SETTLE_TICKS: i32 = 600;
const MAX_NO_ACTION_TIME: i32 = 2400;
const OUTSIDE_RAID_TIMEOUT: i32 = 30;

pub enum RaidEvent {
    Join { raid: i32, wave: i32 },
    Recruit { raid: i32, wave: i32, raiders: Vec<i32> },
    Died { raid: i32, wave: i32, leader: bool, killer: Option<u128> },
    Hurt { raid: i32, health: f32 },
    TookBanner { raid: i32, wave: i32 },
}

impl Game {
    pub(in crate::game) fn apply_raid_event(&mut self, level: usize, raider: i32, event: RaidEvent) {
        match event {
            RaidEvent::Join { raid, wave } => self.add_raid_member(level, raid, wave, raider, true),
            RaidEvent::Recruit { raid, wave, raiders } => {
                for recruit in raiders {
                    self.join_existing(level, raid, wave, recruit);
                }
            }
            RaidEvent::Died { raid, wave, leader, killer } => {
                if let Some((found, _)) = self.shared.world.levels[level].raids.split(raid) {
                    if leader {
                        found.remove_leader(wave);
                    }
                    if let Some(killer) = killer {
                        found.add_hero(killer);
                    }
                }
                self.remove_from_raid(level, raid, raider, false);
            }
            RaidEvent::Hurt { raid, health } => {
                self.refresh_raid_health(level, raid);
                if let Some((found, out)) = self.shared.world.levels[level].raids.split(raid) {
                    found.refresh_health(raider, health);
                    found.update_bar(out);
                }
            }
            RaidEvent::TookBanner { raid, wave } => {
                if let Some(found) = self.shared.world.levels[level].raids.get_mut(raid) {
                    found.set_leader(wave, raider);
                }
            }
        }
        self.deliver_raid_packets(level);
    }

    pub(in crate::game) fn join_existing(&mut self, level: usize, raid: i32, wave: i32, raider: i32) {
        let Some(entity) = self.entities[level].get_mut(raider) else {
            return;
        };
        mob::join_raid(entity, raid, wave);
        self.add_raid_member(level, raid, wave, raider, true);
    }

    pub(in crate::game) fn add_raid_member(&mut self, level: usize, raid: i32, wave: i32, raider: i32, update_health: bool) {
        let Some(entity) = self.entities[level].get(raider) else {
            return;
        };
        let member = Member { id: raider, uuid: entity.uuid, health: mob::health(&entity.data) };
        self.refresh_raid_health(level, raid);
        let raids = &mut self.shared.world.levels[level].raids;
        if let Some((found, out)) = raids.split(raid) {
            found.add_member(wave, member, update_health);
            found.update_bar(out);
            raids.set_dirty();
        }
    }

    pub(in crate::game) fn remove_from_raid(&mut self, level: usize, raid: i32, raider: i32, from_total: bool) {
        self.refresh_raid_health(level, raid);
        let wave = self.entities[level].get(raider).and_then(mob::raider_of).map(|state| state.wave);
        let raids = &mut self.shared.world.levels[level].raids;
        let Some((found, out)) = raids.split(raid) else {
            return;
        };
        let Some(wave) = wave.or_else(|| found.wave_of(raider)) else {
            return;
        };
        let Some(member) = found.remove_member(wave, raider) else {
            return;
        };
        if from_total {
            found.total_health -= member.health;
        }
        found.update_bar(out);
        raids.set_dirty();
        if let Some(state) = self.entities[level].get_mut(raider).and_then(mob::raider_of_mut) {
            state.raid = None;
        }
    }

    pub(in crate::game) fn refresh_raid_health(&mut self, level: usize, raid: i32) {
        let Some(found) = self.shared.world.levels[level].raids.get(raid) else {
            return;
        };
        let members: Vec<i32> = found.members().map(|member| member.id).collect();
        let entities = &mut self.entities[level];
        let healths: Vec<(i32, f32)> = members
            .into_iter()
            .filter_map(|id| {
                let health = match entities.get(id) {
                    Some(entity) => mob::health(&entity.data),
                    None => entities.departed_raider(id)?.health,
                };
                Some((id, health))
            })
            .collect();
        if let Some(found) = self.shared.world.levels[level].raids.get_mut(raid) {
            for (id, health) in healths {
                found.refresh_health(id, health);
            }
        }
    }

    pub(super) fn update_raid_players(&mut self, level: usize, id: i32) {
        let raids = &self.shared.world.levels[level].raids;
        let current: Vec<Viewer> = raids.get(id).map(|raid| raid.bar.viewers().to_vec()).unwrap_or_default();
        let inside: Vec<Viewer> = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && player.is_alive())
            .filter(|(_, player)| raids.raid_at(player.position().map(|axis| axis.floor() as i32)) == Some(id))
            .map(|(connection, player)| Viewer { connection, entity: player.entity_id() })
            .collect();
        self.with_raid(level, id, |raid, out| {
            for viewer in &inside {
                if !current.contains(viewer) {
                    raid.bar.add_player(*viewer, out);
                }
            }
            for viewer in &current {
                if !inside.contains(viewer) {
                    raid.bar.remove_player(*viewer, out);
                }
            }
        });
    }

    pub(super) fn update_raiders(&mut self, level: usize, id: i32) {
        let raid = self.raid_state(level, id);
        let center = raid.center;
        let members: Vec<Member> = raid.members().collect();
        let mut leaving = Vec::new();
        for member in members {
            let Some(entity) = self.entities[level].get(member.id) else {
                let leader = self.entities[level].departed_raider(member.id).is_some_and(|departed| departed.leader);
                leaving.push((member.id, leader));
                continue;
            };
            let block = entity.body.block_position();
            if entity.removed || dist_sqr(center, block) >= RAID_REMOVAL_THRESHOLD_SQR {
                leaving.push((member.id, leads(entity)));
                continue;
            }
            if entity.tick_count <= SETTLE_TICKS {
                continue;
            }
            let idle = mob::state(entity).is_some_and(|state| state.living.no_action_time > MAX_NO_ACTION_TIME);
            let outside = !is_village(&self.shared.world.levels[level], block) && idle;
            let leader = leads(entity);
            let Some(state) = self.entities[level].get_mut(member.id).and_then(mob::raider_of_mut) else {
                continue;
            };
            if outside {
                state.ticks_outside_raid += 1;
            }
            if state.ticks_outside_raid >= OUTSIDE_RAID_TIMEOUT {
                leaving.push((member.id, leader));
            }
        }
        for (raider, leader) in leaving {
            let wave = match self.entities[level].get(raider).and_then(mob::raider_of) {
                Some(state) => Some(state.wave),
                None => self.raid_state(level, id).wave_of(raider),
            };
            self.remove_from_raid(level, id, raider, true);
            self.entities[level].forget_departed_raider(raider);
            if leader
                && let Some(wave) = wave
                && let Some(found) = self.shared.world.levels[level].raids.get_mut(id)
            {
                found.remove_leader(wave);
            }
        }
    }
}

impl Game {
    pub(in crate::game) fn resolve_loaded_raid(&mut self, level: usize, entity: &mut Entity) {
        let Some(raider) = mob::raider_of_mut(entity) else {
            return;
        };
        let Some(id) = raider.loaded_raid.take() else {
            return;
        };
        self.refresh_raid_health(level, id);
        let raider = mob::raider_of_mut(entity).expect("the raider was just read");
        let raids = &mut self.shared.world.levels[level].raids;
        let Some((raid, out)) = raids.split(id) else {
            raider.raid = None;
            return;
        };
        raider.raid = Some(id);
        raider.raid_ended = false;
        let (wave, leader) = (raider.wave, raider.patrol.leader);
        raid.add_member(wave, Member { id: entity.id, uuid: entity.uuid, health: mob::health(&entity.data) }, false);
        raid.update_bar(out);
        if leader {
            raid.set_leader(wave, entity.id);
        }
        raids.set_dirty();
        if leader {
            mob::wear_raid_banner(entity);
        }
        self.deliver_raid_packets(level);
    }

    pub(in crate::game) fn resolve_merged_raid(&mut self, level: usize, id: i32) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        self.resolve_loaded_raid(level, &mut entity);
        self.entities[level].restore(entity);
    }

    pub(super) fn forget_raid(&mut self, level: usize, id: i32) {
        self.entities[level].forget_departed_raid(id);
        for entity in self.entities[level].all_mut() {
            if let Some(raider) = mob::raider_of_mut(entity)
                && raider.raid == Some(id)
            {
                raider.raid_ended = true;
            }
        }
    }
}

fn leads(entity: &Entity) -> bool {
    mob::raider_of(entity).is_some_and(|state| state.patrol.leader)
}
