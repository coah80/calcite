use calcite_ai::{CombatView, Controlled, EndermanView, Glimpse, MobView, PlayerGlimpse};
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_physics::ClipBlock;
use calcite_random::RandomSource;

use super::super::ageable::in_item_tag;
use super::super::gaze::{Gaze, is_looking_at_me};
use super::super::monster::magic_value_at;
use super::super::view::MobCtx;
use super::blink::Blink;
use super::enderman::{CARRY_STATE, STARED_AT, aim, carried_in};
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::world::clip::ClipFluid;
use crate::world::interaction::has_tag;

const HOLDABLE: &str = "minecraft:enderman_holdable";
const GAZE_DISGUISE: &str = "minecraft:gaze_disguise_equipment";
const STARE_CONE: f64 = 0.025;
const CALM_TICKS: i32 = 600;
const BRIGHT: f32 = 0.5;
const FLEE_ROLL: f32 = 30.0;
const FLEE_THRESHOLD: f32 = 0.4;
const FLEE_SCALE: f32 = 2.0;
const BLOCK_CENTER: f64 = 0.5;

const STARE: Gaze = Gaze { cone: STARE_CONE, adjust_for_distance: true, see_through: false };

impl MobCtx<'_> {
    fn blink(&mut self) -> Blink<'_> {
        Blink {
            body: &mut *self.me.body,
            living: &mut *self.me.living,
            navigation: &mut *self.navigation,
            random: &mut *self.random,
            world: self.me.world,
            entities: Some(self.store),
            level: self.me.level,
            size: self.me.size,
            id: self.id,
            uuid: self.uuid,
            silent: self.data.boolean(SILENT),
            passenger: self.passenger,
            alive: true,
        }
    }

    pub(in crate::game::entities::mob) fn enderman_aim(&mut self, target: Option<i32>) {
        let tick_count = self.tick_count;
        let Some(mind) = self.enderman.as_deref_mut() else {
            return;
        };
        let writes = aim(mind, &mut self.me.living.attributes, tick_count, target.is_some());
        self.synched.extend(writes);
    }

    fn looked_at_by(&self, player: &PlayerGlimpse) -> bool {
        if in_item_tag(player.head, GAZE_DISGUISE) {
            return false;
        }
        is_looking_at_me(&self.me.world.levels[self.me.level], self.me.body.position, player, &STARE, &[self.me.eye_y()])
    }

    pub(in crate::game::entities::mob) fn enderman_custom_server_ai_step(&mut self) {
        let Some(mind) = self.enderman.as_deref() else {
            return;
        };
        if !self.bright_outside() || self.tick_count < mind.target_change_time + CALM_TICKS {
            return;
        }
        let brightness = magic_value_at(self.me.world, self.me.level, self.me.body.position, self.me.size.eye_height);
        if brightness <= BRIGHT || !self.me.world.levels[self.me.level].can_see_sky(self.me.body.block_position()) {
            return;
        }
        if self.random.next_float() * FLEE_ROLL < (brightness - FLEE_THRESHOLD) * FLEE_SCALE {
            self.set_target(None);
            EndermanView::teleport(self);
        }
    }
}

impl EndermanView for MobCtx<'_> {
    fn carrying(&self) -> bool {
        carried_in(self.pending(CARRY_STATE)).is_some()
    }

    fn mob_griefing(&self) -> bool {
        self.me.world.rules.boolean(MOB_GRIEFING)
    }

    fn stared_at_by(&self, player: i32) -> bool {
        self.players.iter().find(|seen| seen.glimpse.id == player).is_some_and(|seen| self.looked_at_by(seen))
    }

    fn set_being_stared_at(&mut self) {
        self.synched.push((STARED_AT, calcite_protocol::play::EntityValue::Bool(true)));
    }

    fn passenger(&self) -> bool {
        self.passenger
    }

    fn teleport(&mut self) -> bool {
        let mut effects = Vec::new();
        let moved = self.blink().teleport(&mut effects);
        self.effects.extend(effects);
        moved
    }

    fn teleport_towards(&mut self, target: &Glimpse) -> bool {
        let mut effects = Vec::new();
        let moved = self.blink().teleport_towards(target, &mut effects);
        self.effects.extend(effects);
        moved
    }

    fn leave_block(&mut self, block: [i32; 3]) {
        self.strike(Effect::LeaveCarried(block));
    }

    fn take_block(&mut self, block: [i32; 3]) {
        let level = &self.me.world.levels[self.me.level];
        let state = level.block(block);
        let [x, _, z] = self.me.body.block_position();
        let row = f64::from(block[1]) + BLOCK_CENTER;
        let from = [f64::from(x) + BLOCK_CENTER, row, f64::from(z) + BLOCK_CENTER];
        let to = [f64::from(block[0]) + BLOCK_CENTER, row, f64::from(block[2]) + BLOCK_CENTER];
        let context = self.collision_context();
        let reachable = level.clip_for(from, to, (ClipBlock::Outline, ClipFluid::None), &context).pos == block;
        if !has_tag(state, HOLDABLE) || !reachable {
            return;
        }
        self.strike(Effect::TakeCarried(block, state));
    }
}
