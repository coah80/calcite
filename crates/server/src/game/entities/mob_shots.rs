use calcite_math::JavaFloat;
use calcite_data::entity_type_id;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::arrow::{ArrowKind, set_pierce_level};
use super::mob::{self, Shot};
use super::projectile::{Throwable, shoot, throw_of, with_effect_added};
use super::{Behavior, Entity, create_entity, default_stack};
use crate::game::Game;
use crate::game::enchanted::{item_scene, weapon_value};
use crate::game::enchanted_conditions::tool_checks;
use crate::game::play::EffectInstance;
use crate::game::play::item_use::is_arrow;

const ARROW: &str = "minecraft:arrow";
const TRIDENT: &str = "minecraft:trident";
const ICE_BALL: &str = "minecraft:ice_ball";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const PIERCING: &str = "minecraft:projectile_piercing";
const HAND_DROP: f32 = 0.1;
const TARGET_HEIGHT_SHARE: f64 = 0.333_333_333_333_333_3;
const GRAVITY_TO_LIFT: f64 = 4.0;
const VELOCITY: f32 = 1.6;
const BASE_UNCERTAINTY: i32 = 14;
const UNCERTAINTY_PER_DIFFICULTY: i32 = 4;
const DAMAGE_PER_POWER: f32 = 2.0;
const DAMAGE_PER_DIFFICULTY: f64 = 0.11;
const DAMAGE_SPREAD: f64 = 0.57425;
const BURN_TICKS: i32 = 2000;
const VEHICLE_LOOK_SPEED: f32 = 30.0;
const FULL_TURN: f32 = 360.0;
const MAX_PITCH: f32 = 90.0;

fn held_projectile(equipment: &mob::MobEquipment) -> ItemStack {
    [EquipmentSlot::OffHand, EquipmentSlot::MainHand]
        .into_iter()
        .filter_map(|hand| equipment.get(hand))
        .find(|stack| is_arrow(stack))
        .cloned()
        .unwrap_or_else(|| default_stack(ARROW).expect("vanilla has arrows"))
}

fn lobbed_at(origin: [f64; 3], (target, height): ([f64; 3], f32), gravity: f64) -> [f64; 3] {
    let xd = target[0] - origin[0];
    let yd = target[1] + f64::from(height) * TARGET_HEIGHT_SHARE - origin[1];
    let zd = target[2] - origin[2];
    let distance = (xd * xd + zd * zd).sqrt();
    [xd, yd + distance * (gravity * GRAVITY_TO_LIFT), zd]
}

fn with_effect(stack: &mut ItemStack, effect: EffectInstance) {
    let contents = with_effect_added(stack.component(POTION_CONTENTS).cloned(), &effect);
    stack.set_component(POTION_CONTENTS, contents);
}

pub(super) fn aim_uncertainty(difficulty: u8) -> f32 {
    (BASE_UNCERTAINTY - i32::from(difficulty) * UNCERTAINTY_PER_DIFFICULTY) as f32
}

impl Game {
    pub(in crate::game) fn mob_shoot(&mut self, level: usize, shooter: i32, shot: &Shot) {
        let Some((origin, bow, projectile, uuid)) = self.entities[level].get(shooter).and_then(|entity| {
            let mob = mob::state(entity)?;
            let bow = mob.equipment.get(shot.hand)?.clone();
            let [x, y, z] = shot.from;
            Some(([x, y + f64::from(entity.size().eye_height) - f64::from(HAND_DROP), z], bow, held_projectile(&mob.equipment), entity.uuid))
        }) else {
            return;
        };
        let Some((target, height)) = self.target_body(level, shot.target) else {
            return;
        };
        let kind = ArrowKind::of_item(projectile.item).unwrap_or(ArrowKind::Arrow);
        let Some(mut arrow) = create_entity(kind.entity(), self.shared.next_entity_id()) else {
            return;
        };
        arrow.body.position = origin;
        let mut item = projectile.copy_with_count(1);
        if let Some((effect, ticks)) = shot.arrow_effect.filter(|_| kind == ArrowKind::Arrow) {
            with_effect(&mut item, EffectInstance::new(effect, ticks, 0, false, true));
        }
        self.arm_mob_arrow(level, &mut arrow, (&bow, &projectile, &item), (uuid, shooter), shot.power);
        if shot.burning {
            mob::ignite(&mut arrow, BURN_TICKS);
        }
        let gravity = arrow.gravity(super::arrow::GRAVITY);
        shoot(&mut arrow, lobbed_at(origin, (target, height), gravity), VELOCITY, self.mob_aim_uncertainty());
        let info = calcite_plugins::world_events::Shot { shooter: uuid, projectile: arrow.uuid, bow: &bow, ammo: &projectile, offhand: shot.hand == EquipmentSlot::OffHand, force: shot.power, consume: false };
        self.shoot_bow(level, arrow, info);
    }

    pub(in crate::game) fn mob_throw_trident(&mut self, level: usize, thrower: i32, target: i32, [x, y, z]: [f64; 3]) {
        let Some((origin, stack, uuid)) = self.entities[level].get(thrower).and_then(|entity| {
            let mob = mob::state(entity)?;
            let held = mob.equipment.get(EquipmentSlot::MainHand).filter(|stack| mob::held_is(stack, TRIDENT)).cloned();
            let stack = held.or_else(|| default_stack(TRIDENT))?;
            Some(([x, y + f64::from(entity.size().eye_height) - f64::from(HAND_DROP), z], stack, entity.uuid))
        }) else {
            return;
        };
        let Some(body) = self.target_body(level, target) else {
            return;
        };
        let Some(mut trident) = entity_type_id(TRIDENT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        trident.body.position = origin;
        let Entity { data, behavior, .. } = &mut trident;
        if let Behavior::Arrow(state) = behavior {
            state.hold_trident(data, &stack);
            state.pick_up_components(&stack);
            state.owner = Some(uuid);
            state.owner_id = Some(thrower);
        }
        crate::game::entities::arrow::settle_loyalty(&mut trident, &self.shared.world.levels[level]);
        let gravity = trident.gravity(super::arrow::GRAVITY);
        shoot(&mut trident, lobbed_at(origin, body, gravity), VELOCITY, self.mob_aim_uncertainty());
        self.launch_entity(level, trident, &stack);
    }

    pub(in crate::game) fn mob_throw_ice_ball(&mut self, level: usize, thrower: i32, target: i32, [x, y, z]: [f64; 3]) {
        let Some((origin, stack, uuid)) = self.entities[level].get(thrower).and_then(|entity| {
            let mob = mob::state(entity)?;
            let held = mob.equipment.get(EquipmentSlot::MainHand).filter(|stack| mob::held_is(stack, ICE_BALL)).cloned();
            let stack = held.or_else(|| default_stack(ICE_BALL))?;
            Some(([x, y + f64::from(entity.size().eye_height) - f64::from(HAND_DROP), z], stack, entity.uuid))
        }) else {
            return;
        };
        let Some(body) = self.target_body(level, target) else {
            return;
        };
        let Some(mut ball) = throw_of(stack.item).and_then(|throw| create_entity(throw.entity, self.shared.next_entity_id())) else {
            return;
        };
        ball.body.position = origin;
        let Entity { data, behavior, .. } = &mut ball;
        if let Behavior::Projectile(state) = behavior {
            state.set_item(data, &stack);
            state.owner = Some(uuid);
            state.owner_id = Some(thrower);
        }
        let gravity = ball.gravity(Throwable::IceBall.gravity());
        shoot(&mut ball, lobbed_at(origin, body, gravity), VELOCITY, self.mob_aim_uncertainty());
        self.launch_entity(level, ball, &stack);
    }

    pub(in crate::game) fn mob_aim_uncertainty(&self) -> f32 {
        aim_uncertainty(self.shared.difficulty())
    }

    pub(in crate::game) fn mob_lob(&mut self, level: usize, thrower: i32, lob: &mob::Lob) {
        let Some((uuid, id)) = self.entities[level].get(thrower).map(|entity| (entity.uuid, entity.id)) else {
            return;
        };
        let Some(mut projectile) = create_entity(lob.entity, self.shared.next_entity_id()) else {
            return;
        };
        projectile.body.position = lob.position;
        if let Behavior::Projectile(state) = &mut projectile.behavior {
            if let Some(stack) = &lob.stack {
                state.set_item(&mut projectile.data, stack);
            }
            state.owner = Some(uuid);
            state.owner_id = Some(id);
        }
        shoot(&mut projectile, lob.direction, lob.power, lob.uncertainty);
        match &lob.stack {
            Some(stack) => { self.launch_entity(level, projectile, stack); }
            None => self.spawn_entity(level, projectile),
        }
    }

    pub(in crate::game) fn mob_fireball(&mut self, level: usize, shooter: i32, fireball: &mob::Fireball) {
        let Some((uuid, id)) = self.entities[level].get(shooter).map(|entity| (entity.uuid, entity.id)) else {
            return;
        };
        let Some(mut projectile) = create_entity(fireball.kind, self.shared.next_entity_id()) else {
            return;
        };
        projectile.snap_to(fireball.position);
        projectile.body.rotation = fireball.rotation;
        if let Behavior::Projectile(state) = &mut projectile.behavior {
            state.owner = Some(uuid);
            state.owner_id = Some(id);
            if let Some(power) = fireball.explosion_power {
                state.explosion_power = power;
            }
            projectile.body.delta = fireball.movement(state.acceleration);
        }
        if fireball.dangerous {
            projectile.data.set(calcite_data::entity_data_ids::WITHER_SKULL_DATA_DANGEROUS, calcite_protocol::play::EntityValue::Bool(true));
        }
        projectile.body.needs_sync = true;
        self.spawn_entity(level, projectile);
    }

    pub(super) fn target_body(&self, level: usize, id: i32) -> Option<([f64; 3], f32)> {
        if let Some(connection) = self.entities[level].player_connection(id) {
            let player = self.player(connection)?;
            return Some((player.position(), player.dimensions(&self.shared).height));
        }
        let entity = self.entities[level].get(id)?;
        Some((entity.body.position, entity.size().height))
    }

    fn arm_mob_arrow(&self, level: usize, arrow: &mut Entity, (bow, projectile, item): (&ItemStack, &ItemStack, &ItemStack), (uuid, shooter): (u128, i32), power: f32) {
        let pierce = (weapon_value(bow, PIERCING, &item_scene(projectile.item), &mut tool_checks(&self.shared.world.levels[level], projectile), 0.0) as i32).max(0);
        let difficulty = f64::from(self.shared.difficulty());
        let Entity { data, behavior, .. } = arrow;
        if let Behavior::Arrow(state) = behavior {
            state.set_item(data, item);
            state.pick_up_components(item);
            state.owner = Some(uuid);
            state.owner_id = Some(shooter);
            state.weapon = Some(bow.clone());
        }
        if pierce > 0 {
            set_pierce_level(data, pierce as u8);
        }
        let bonus = arrow.random.triangle(difficulty * DAMAGE_PER_DIFFICULTY, DAMAGE_SPREAD);
        if let Behavior::Arrow(state) = &mut arrow.behavior {
            state.base_damage = f64::from(power * DAMAGE_PER_POWER) + bonus;
        }
    }
}

impl Game {
    pub(in crate::game) fn vehicle_look_at(&mut self, level: usize, vehicle: i32, target: &calcite_ai::Glimpse) {
        let Some(entity) = self.entities[level].get_mut(vehicle) else {
            return;
        };
        let position = entity.body.position;
        let eye_y = position[1] + f64::from(entity.size().eye_height);
        let [y_rot, x_rot] = calcite_ai::look_at_rotation(position, eye_y, target, entity.body.rotation, VEHICLE_LOOK_SPEED);
        if x_rot.is_finite() {
            entity.body.rotation[1] = (x_rot % FULL_TURN).java_clamp(-MAX_PITCH, MAX_PITCH);
        }
        if y_rot.is_finite() {
            entity.body.rotation[0] = y_rot;
        }
    }
}
