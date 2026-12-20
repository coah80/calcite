use calcite_items::ItemStack;
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::sounds::registered;
use super::{Held, Swing, UseOrigin, UseResult};
use crate::game::entities::projectile::{Throw, aim, shoot, throw_of, with_source_movement};
use crate::game::entities::{Behavior, create_entity};

const HAND_DROP: f32 = 0.1;
const PITCH: f32 = 0.4;
const PITCH_SPREAD: f32 = 0.4;
const PITCH_BASE: f32 = 0.8;

impl PlayListener {
    pub(super) fn throw_projectile(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let Some(throw) = throw_of(stack.item) else {
            return UseResult::Pass;
        };
        self.play_throw_sound(throw, origin);
        if !self.launch(throw, stack, origin, f64::from(HAND_DROP)) {
            return UseResult::Pass;
        }
        self.finish_throw(stack, origin)
    }

    pub(super) fn throw_wind_charge(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let Some(throw) = throw_of(stack.item) else {
            return UseResult::Pass;
        };
        if !self.launch(throw, stack, origin, 0.0) {
            return UseResult::Pass;
        }
        self.play_throw_sound(throw, origin);
        self.finish_throw(stack, origin)
    }

    fn play_throw_sound(&mut self, throw: &Throw, origin: &mut UseOrigin) {
        let roll = origin.shared.world.levels[self.level].random.next_float();
        let pitch = PITCH / (roll * PITCH_SPREAD + PITCH_BASE);
        self.sound_for_all(registered(throw.sound), throw.source, throw.volume, pitch, &mut origin.context());
    }

    fn launch(&mut self, throw: &Throw, stack: &ItemStack, origin: &mut UseOrigin, drop: f64) -> bool {
        let Some(mut entity) = create_entity(throw.entity, origin.shared.next_entity_id()) else {
            return false;
        };
        let [x, y, z] = self.movement.body.position;
        entity.body.position = [x, y + self.eye_height(origin.shared) - drop, z];
        if let Behavior::Projectile(projectile) = &mut entity.behavior {
            projectile.set_item(&mut entity.data, stack);
            projectile.owner = Some(self.uuid());
            projectile.owner_id = Some(self.entity_id);
        }
        let [y_rot, x_rot] = self.movement.body.rotation;
        shoot(&mut entity, aim(x_rot, y_rot, throw.pitch_offset), throw.power, throw.uncertainty);
        entity.body.delta = with_source_movement(entity.body.delta, self.movement.known_movement(), self.movement.body.on_ground);
        self.spawn_launched(entity, stack, origin.shared, origin.commands);
        true
    }

    fn finish_throw(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        self.award_item_used(stack.item, origin.commands, origin.scores);
        if !self.has_infinite_materials() {
            stack.count -= 1;
        }
        UseResult::Success {
            swing: Swing::Predicted,
            held: Held::Same,
        }
    }
}
