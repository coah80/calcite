use calcite_data::{DispenseBehavior, GameEvent, ShootProjectile};
use calcite_items::{ItemStack, Patch};

use super::Game;
use super::entities::{Behavior, Entity, vibration_source};
use super::play::body::Footstep;
use super::sounds::NEUTRAL;
use crate::world::dispensing::item_dispense_behaviors;
use crate::world::game_events::Context;

const DOWN: [f64; 3] = [0.0, -1.0, 0.0];
const SPAWNED_EVENT: i32 = 3021;
const ENTITY_PLACE: &str = "minecraft:entity_place";

fn own(entity: &mut Entity, (uuid, id): (u128, i32)) {
    match &mut entity.behavior {
        Behavior::Projectile(projectile) => {
            projectile.owner = Some(uuid);
            projectile.owner_id = Some(id);
        }
        Behavior::Arrow(arrow) => {
            arrow.owner = Some(uuid);
            arrow.owner_id = Some(id);
        }
        _ => {}
    }
}

impl Game {
    pub(in crate::game) fn spawn_ominous_item(&mut self, level: usize, id: i32) {
        let Some(spawner) = self.entities[level].get(id) else {
            return;
        };
        let (position, block, uuid) = (spawner.body.position, spawner.body.block_position(), spawner.uuid);
        let Behavior::ItemSpawner(state) = &spawner.behavior else {
            return;
        };
        let stack = state.item.clone();
        if stack.is_empty() {
            return;
        }
        let spawned = match self.dispensed_projectile(&stack) {
            Some(projectile) => {
                let shot = item_dispense_behaviors(&stack)
                    .iter()
                    .find_map(|behavior| match behavior {
                        DispenseBehavior::ShootProjectile(shot) => Some(*shot),
                        _ => None,
                    })
                    .unwrap_or(ShootProjectile::DEFAULT);
                let sampled = shot.sound.zip(self.entities[level].get_mut(id)).map(|(sound, spawner)| {
                    let volume = sound.volume.sample(&mut spawner.random);
                    (sound.sound, volume, sound.pitch.sample(&mut spawner.random))
                });
                if let Some((sound, volume, pitch)) = sampled {
                    self.play_footstep(level, &Footstep { sound, volume, pitch, position }, NEUTRAL, None);
                }
                let spawned = projectile.entity.id;
                self.launch_projectile(level, projectile, &shot, (position, DOWN), &stack, None);
                if let Some(projectile) = self.entities[level].get_mut(spawned) {
                    own(projectile, (uuid, id));
                }
                spawned
            }
            None => {
                let Some(item) = super::block_drops::item_entity(&self.shared, position, None, stack, 0) else {
                    return;
                };
                let spawned = item.id;
                self.spawn_entity(level, item);
                spawned
            }
        };
        self.shared.world.levels[level].level_event(SPAWNED_EVENT, block, 1);
        self.send_level_events(level);
        let source = self.entities[level].get(spawned).map(vibration_source);
        self.shared.world.levels[level].game_event(GameEvent::named(ENTITY_PLACE), position, Context::of(source, None));
        if let Some(spawner) = self.entities[level].get_mut(id)
            && let Behavior::ItemSpawner(state) = &mut spawner.behavior
        {
            state.set_item(&mut spawner.data, ItemStack::new(0, 0, Patch::default()));
        }
    }
}
