use crate::outbox::Outbox;
use calcite_random::RandomSource;

use super::body::{Afflicted, Bearing, Immersion, Physique, Place};
use crate::game::entities::mob::block_particles::body_particle_draws;
use super::{PlayListener, Pose, SPECTATOR};
use crate::game::Shared;
use crate::game::entities::wetness::{draw_splash_particles, splash_volume};

const SPLASH: &str = "minecraft:entity.player.splash";
const SPLASH_EVENT: &str = "minecraft:splash";
const HIGH_SPEED_SPLASH: &str = "minecraft:entity.player.splash.high_speed";
const HIGH_SPEED: f32 = 0.25;
const PITCH_SPREAD: f32 = 0.4;

impl PlayListener {
    pub fn is_swimming(&self) -> bool {
        !self.abilities.flying() && self.game_mode != SPECTATOR && self.entity_data.swimming()
    }

    pub fn in_water(&self) -> bool {
        self.movement.wetness.in_water()
    }

    pub fn in_lava(&self) -> bool {
        self.movement.wetness.in_lava()
    }

    pub(super) fn physique(&self, shared: &Shared) -> Physique {
        Physique::of(&self.attributes, &self.entity_data, &self.bearing(), self.immersion(shared), self.afflicted()).colliding(self.collider()).after_powder_snow(self.timers.was_in_powder_snow)
    }

    pub(super) fn bearing(&self) -> Bearing {
        Bearing {
            flying: self.abilities.flying(),
            spectator: self.game_mode == SPECTATOR,
            swimming: self.is_swimming(),
            fall_flying: self.entity_data.fall_flying(),
        }
    }

    pub(super) fn immersion(&self, shared: &Shared) -> Immersion {
        self.movement.wetness.immersion(crate::game::entities::wetness::fluid_jump_threshold(self.dimensions(shared).eye_height))
    }

    pub(super) fn afflicted(&self) -> Afflicted {
        Afflicted::of(&self.effects)
    }

    pub fn set_vehicle_cover(&mut self, cover: Option<crate::physics::Aabb>) {
        self.movement.wetness.vehicle_cover = cover;
    }

    pub(super) fn tick_fluids(&mut self, shared: &Shared, commands: &Outbox) -> Option<bool> {
        self.sprint_particle_draws(shared);
        self.situated(shared, commands, |movement, situation| movement.update_fluid_interaction(situation));
        self.play_splash(shared);
        let free = self.entity_data.sprinting() && self.vehicle.is_none();
        let feet = self.movement.body.block_position();
        let swimming = !self.abilities.flying() && self.movement.wetness.swimming(self.is_swimming(), free, || shared.world.levels[self.level].fluid(feet).kind());
        (swimming != self.entity_data.swimming()).then_some(swimming)
    }

    fn sprint_particle_draws(&mut self, shared: &Shared) {
        if !self.entity_data.sprinting() || self.in_water() || self.in_lava() || self.game_mode == SPECTATOR || self.entity_data.pose() == Pose::Crouching || !self.alive() {
            return;
        }
        let place = Place { world: &shared.world, level: self.level, size: self.dimensions(shared) };
        body_particle_draws(&self.movement.body, &mut self.random, &place);
    }

    pub(super) fn play_splash(&mut self, shared: &Shared) {
        let Some(delta) = self.movement.take_splash() else {
            return;
        };
        if self.game_mode == SPECTATOR {
            return;
        }
        let volume = splash_volume(delta);
        let sound = if volume < HIGH_SPEED { SPLASH } else { HIGH_SPEED_SPLASH };
        let pitch = 1.0 + (self.random.next_float() - self.random.next_float()) * PITCH_SPREAD;
        let width = self.dimensions(shared).width;
        draw_splash_particles(&mut self.random, width);
        self.play_sound_to_others(sound, volume, pitch, shared);
        self.vibrate(SPLASH_EVENT);
    }

    pub(in crate::game) fn set_swimming(&mut self, swimming: bool) {
        self.entity_data.set_swimming(swimming);
    }
}
