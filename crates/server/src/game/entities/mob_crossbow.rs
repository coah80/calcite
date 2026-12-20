use calcite_data::SoundHolder;
use calcite_items::{EquipmentSlot, ItemStack, Value};
use calcite_protocol::play::Sound;
use calcite_random::RandomSource;

use super::arrow::{ArrowKind, Pickup, set_pierce_level};
use super::projectile::rocket::{new_rocket, shot_at_angle};
use super::mob_shots::aim_uncertainty;
use super::projectile::{Spread, shoot};
use super::{Behavior, Entity, create_entity, default_stack, mob};
use crate::game::Game;
use crate::game::enchanted::{item_scene, weapon_value};
use crate::game::enchanted_conditions::{mob_value, tool_checks};
use crate::world::Level;
use crate::game::play::body::{Footstep, view_vector};
use crate::game::sounds::{PlacedSound, holder_packet};
use crate::game::play::item_use::{charging_sounds, is_arrow, is_rocket, rotated, shot_pitch};

const CROSSBOW: &str = "minecraft:crossbow";
const ARROW: &str = "minecraft:arrow";
const INTANGIBLE: &str = "minecraft:intangible_projectile";
const PIERCING: &str = "minecraft:projectile_piercing";
const SHOOT_SOUND: &str = "minecraft:item.crossbow.shoot";
const HIT_SOUND: &str = "minecraft:item.crossbow.hit";
const PLAYERS: i32 = 7;
const START_PERCENT: f32 = 0.2;
const MID_PERCENT: f32 = 0.5;
const CHARGE_VOLUME: f32 = 0.5;
const LOADED_PITCH_SPREAD: f32 = 0.5;
const LOADED_PITCH_BASE: f32 = 1.0;
const LOADED_PITCH_LIFT: f32 = 0.2;
const MOB_POWER: f32 = 1.6;
const ARROW_DROP: f32 = 0.1;
const ROCKET_DROP: f32 = 0.15;
const TARGET_HEIGHT_SHARE: f64 = 0.333_333_333_333_333_3;
const LIFT_PER_DISTANCE: f32 = 0.2;
const ARROW_WEAR: i32 = 1;
const ROCKET_WEAR: i32 = 3;
const UP_TILT: f32 = 90.0;
const DEGENERATE_RIGHT: f64 = 1.0E-7;

pub fn is_crossbow(stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|stack| !stack.is_empty() && mob::held_is(stack, CROSSBOW))
}

pub fn crossbow_slot(equipment: &mob::MobEquipment) -> EquipmentSlot {
    if is_crossbow(equipment.get(EquipmentSlot::MainHand)) { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand }
}

fn supported(stack: &ItemStack) -> bool {
    is_arrow(stack) || is_rocket(stack)
}

fn held_ammo(equipment: &mob::MobEquipment) -> Option<(Option<EquipmentSlot>, ItemStack)> {
    for hand in [EquipmentSlot::OffHand, EquipmentSlot::MainHand] {
        if let Some(stack) = equipment.get(hand).filter(|stack| supported(stack)) {
            return Some((Some(hand), stack.clone()));
        }
    }
    Some((None, default_stack(ARROW)?))
}

fn draw(entity: &mut Entity, weapon: &ItemStack, place: &Level) -> Option<Vec<ItemStack>> {
    let (ammo_slot, mut ammo) = held_ammo(&mob::state(entity)?.equipment)?;
    let original = ammo.clone();
    let count = (mob_value(entity, place, (weapon, "minecraft:projectile_count"), 1.0) as i32).max(0);
    let Behavior::Mob(state) = &mut entity.behavior else {
        return None;
    };
    let equipment = &mut state.equipment;
    let mut drawn = Vec::new();
    for index in 0..count {
        let source = if index == 0 { &ammo } else { &original };
        let used = if index > 0 { 0 } else { weapon_value(weapon, "minecraft:ammo_use", &item_scene(source.item), &mut tool_checks(place, source), 1.0) as i32 };
        if used > source.count {
            continue;
        }
        if used == 0 {
            let mut copy = source.copy_with_count(1);
            copy.set_component(INTANGIBLE, Value::Unit);
            drawn.push(copy);
            continue;
        }
        let taken = ammo.split(used);
        if let Some(hand) = ammo_slot {
            equipment.set(hand, Some(ammo.clone()).filter(|stack| !stack.is_empty()));
        }
        if !taken.is_empty() {
            drawn.push(taken);
        }
    }
    Some(drawn)
}

fn rotate_axis([x, y, z]: [f32; 3], angle: f32, [ax, ay, az]: [f32; 3]) -> [f32; 3] {
    let one = |value: f32| value.abs() == 1.0;
    if ay == 0.0 && az == 0.0 && one(ax) {
        let (sin, cos) = sin_cos(ax * angle);
        return [x, y * cos - z * sin, y * sin + z * cos];
    }
    if ax == 0.0 && az == 0.0 && one(ay) {
        let (sin, cos) = sin_cos(ay * angle);
        return [x * cos + z * sin, y, -x * sin + z * cos];
    }
    if ax == 0.0 && ay == 0.0 && one(az) {
        let (sin, cos) = sin_cos(az * angle);
        return [x * cos - y * sin, x * sin + y * cos, z];
    }
    let half = angle * 0.5;
    let (sin, qw) = sin_cos(half);
    let (qx, qy, qz) = (ax * sin, ay * sin, az * sin);
    let (w2, x2, y2, z2, zw) = (qw * qw, qx * qx, qy * qy, qz * qz, qz * qw);
    let (xy, xz, yw, yz, xw) = (qx * qy, qx * qz, qy * qw, qy * qz, qx * qw);
    [
        (w2 + x2 - z2 - y2) * x + (-zw + xy - zw + xy) * y + (yw + xz + xz + yw) * z,
        (xy + zw + zw + xy) * x + (y2 - z2 + w2 - x2) * y + (yz + yz - xw - xw) * z,
        (xz - yw + xz - yw) * x + (yz + yz + xw + xw) * y + (z2 - y2 - x2 + w2) * z,
    ]
}

fn sin_cos(angle: f32) -> (f32, f32) {
    let sin = calcite_math::sin(f64::from(angle)) as f32;
    let cos = (f64::from(1.0 - sin * sin)).sqrt() as f32;
    let tau = std::f64::consts::TAU as f32;
    let a = angle + std::f64::consts::FRAC_PI_2 as f32;
    let mut b = a - ((a / tau) as i32) as f32 * tau;
    if b < 0.0 {
        b += tau;
    }
    (sin, if b >= std::f64::consts::PI as f32 { -cos } else { cos })
}

fn cross([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]) -> [f32; 3] {
    [ay * bz + -az * by, az * bx + -ax * bz, ax * by + -ay * bx]
}

fn length_sqr([x, y, z]: [f32; 3]) -> f32 {
    x * x + (y * y + z * z)
}

fn shot_vector(up: [f64; 3], [xd, yd, zd]: [f64; 3], angle: f32) -> [f32; 3] {
    let original = [xd as f32, yd as f32, zd as f32];
    let scale = 1.0 / (f64::from(length_sqr(original))).sqrt() as f32;
    let view = original.map(|axis| axis * scale);
    let mut right = cross(view, [0.0, 1.0, 0.0]);
    if f64::from(length_sqr(right)) <= DEGENERATE_RIGHT {
        right = cross(view, up.map(|axis| axis as f32));
    }
    let pitched = rotate_axis(view, std::f64::consts::FRAC_PI_2 as f32, right);
    rotate_axis(view, angle * calcite_java::mth::DEG_TO_RAD, pitched)
}

struct Bolt {
    projectile: ItemStack,
    index: usize,
    angle: f32,
}

impl Game {
    pub(in crate::game) fn mob_charge_crossbow(&mut self, level: usize, id: i32, slot: EquipmentSlot, (percent, position): (f32, [f64; 3])) {
        let Some((held, source)) = self.entities[level].get(id).and_then(|entity| {
            let state = mob::state(entity)?;
            Some((state.equipment.get(slot)?.clone(), state.sound_source()))
        }) else {
            return;
        };
        let sounds = charging_sounds(&held);
        let charging = &mut self.shared.crossbow_charging;
        if percent < START_PERCENT {
            *charging = Default::default();
        }
        let start = percent >= START_PERCENT && !charging.start_played;
        charging.start_played |= start;
        let mid = percent >= MID_PERCENT && !charging.mid_played;
        charging.mid_played |= mid;
        for sound in [sounds.start.filter(|_| start), sounds.mid.filter(|_| mid)].into_iter().flatten() {
            self.play_charging_sound(level, sound, PLAYERS, position, (CHARGE_VOLUME, 1.0));
        }
        if percent < 1.0 || !held.charged_projectiles().is_empty() || !self.load_mob_crossbow(level, id, slot) {
            return;
        }
        if let Some(sound) = sounds.end {
            let roll = self.shared.world.levels[level].random.next_float();
            let pitch = 1.0 / (roll * LOADED_PITCH_SPREAD + LOADED_PITCH_BASE) + LOADED_PITCH_LIFT;
            self.play_charging_sound(level, sound, source, position, (1.0, pitch));
        }
    }

    fn play_charging_sound(&self, level: usize, sound: SoundHolder, source: i32, position: [f64; 3], (volume, pitch): (f32, f32)) {
        let seed = self.shared.world.levels[level].sound_seeds.borrow_mut().next_long();
        let (packet, range) = holder_packet(sound, &Sound { source, position, volume, pitch, seed });
        self.send_sound(&PlacedSound { range, level, position, volume, packet }, None);
    }

    fn load_mob_crossbow(&mut self, level: usize, id: i32, slot: EquipmentSlot) -> bool {
        let place = &self.shared.world.levels[level];
        let Some(entity) = self.entities[level].get_mut(id) else {
            return false;
        };
        let Some(mut held) = mob::state(entity).and_then(|state| state.equipment.get(slot).cloned()) else {
            return false;
        };
        let drawn = draw(entity, &held, place).unwrap_or_default();
        if drawn.is_empty() {
            return false;
        }
        held.set_charged_projectiles(&drawn);
        let Behavior::Mob(state) = &mut entity.behavior else {
            return false;
        };
        state.equipment.set(slot, Some(held));
        true
    }

    pub(in crate::game) fn mob_shoot_crossbow(&mut self, level: usize, id: i32) {
        let target = self.valid_mob_target(level, id);
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let bolts = Self::unload_crossbow(&mut entity, &self.shared.world.levels[level]);
        let mut effects = Vec::new();
        for bolt in bolts {
            let Some(state) = mob::state(&entity) else {
                break;
            };
            let slot = crossbow_slot(&state.equipment);
            let Some(weapon) = state.equipment.get(slot).filter(|weapon| is_crossbow(Some(weapon))).cloned() else {
                break;
            };
            if let Some(projectile) = self.mob_bolt(level, &mut entity, (&weapon, &bolt), target) {
                let info = calcite_plugins::world_events::Shot { shooter: entity.uuid, projectile: projectile.uuid, bow: &weapon, ammo: &bolt.projectile, offhand: slot == EquipmentSlot::OffHand, force: MOB_POWER, consume: true };
                self.entities[level].restore(entity);
                let fired = self.shoot_bow(level, projectile, info);
                let Some(shooter) = self.entities[level].take(id) else { return };
                entity = shooter;
                if fired != Some(true) && let Some(state) = mob::state_mut(&mut entity) {
                    let mut charged = weapon.charged_projectiles();
                    charged.push(bolt.projectile.clone());
                    let mut restored = weapon;
                    restored.set_charged_projectiles(&charged);
                    state.equipment.set(slot, Some(restored));
                }
                if fired.is_none() { continue; }
            }
            let wear = if is_rocket(&bolt.projectile) { ROCKET_WEAR } else { ARROW_WEAR };
            let place = &self.shared.world.levels[level];
            place.random.draw_shared(|random| mob::hurt_and_break(&mut entity, (slot, wear), (place, random), &mut effects));
            if mob::state(&entity).and_then(|state| state.equipment.get(slot)).is_none() {
                break;
            }
        }
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
    }

    fn unload_crossbow(entity: &mut Entity, place: &Level) -> Vec<Bolt> {
        let Some(state) = mob::state(entity) else {
            return Vec::new();
        };
        let slot = crossbow_slot(&state.equipment);
        let Some(mut weapon) = state.equipment.get(slot).filter(|weapon| is_crossbow(Some(weapon))).cloned() else {
            return Vec::new();
        };
        let projectiles = weapon.charged_projectiles();
        if projectiles.is_empty() {
            return Vec::new();
        }
        weapon.set_charged_projectiles(&[]);
        let spread = mob_value(entity, place, (&weapon, "minecraft:projectile_spread"), 0.0).max(0.0);
        let Behavior::Mob(state) = &mut entity.behavior else {
            return Vec::new();
        };
        state.equipment.set(slot, Some(weapon));
        let mut angles = Spread::new(projectiles.len(), spread);
        let mut bolts = Vec::new();
        for (index, projectile) in projectiles.into_iter().enumerate().filter(|(_, projectile)| !projectile.is_empty()) {
            let angle = angles.next_angle(index);
            bolts.push(Bolt { projectile, index, angle });
        }
        bolts
    }

    fn mob_bolt(&mut self, level: usize, shooter: &mut Entity, (weapon, bolt): (&ItemStack, &Bolt), target: Option<i32>) -> Option<Entity> {
        let [x, y, z] = shooter.body.position;
        let eye_y = y + f64::from(shooter.size().eye_height);
        let owner = (shooter.uuid, shooter.id);
        let mut projectile = if is_rocket(&bolt.projectile) {
            let mut rocket = new_rocket(self.shared.next_entity_id(), [x, eye_y - f64::from(ROCKET_DROP), z], &bolt.projectile, Some(owner))?;
            shot_at_angle(&mut rocket);
            rocket
        } else {
            mob_arrow(self.shared.next_entity_id(), [x, eye_y - f64::from(ARROW_DROP), z], (weapon, &bolt.projectile, &self.shared.world.levels[level]), owner)?
        };
        let [y_rot, x_rot] = shooter.body.rotation;
        let up = view_vector(x_rot - UP_TILT, y_rot);
        let direction = match target.and_then(|target| self.target_body(level, target)) {
            Some(([tx, ty, tz], height)) => {
                let (xd, zd) = (tx - x, tz - z);
                let distance = (xd * xd + zd * zd).sqrt();
                let yd = ty + f64::from(height) * TARGET_HEIGHT_SHARE - projectile.body.position[1] + distance * f64::from(LIFT_PER_DISTANCE);
                shot_vector(up, [xd, yd, zd], bolt.angle)
            }
            None => rotated(view_vector(x_rot, y_rot), up, bolt.angle),
        };
        shoot(&mut projectile, direction.map(f64::from), MOB_POWER, aim_uncertainty(self.shared.difficulty()));
        let pitch = shot_pitch(bolt.index, &mut shooter.random);
        if let Some(state) = mob::state(shooter)
            && !shooter.data.boolean(super::data::SILENT)
        {
            let step = Footstep { sound: mob::sound_id(SHOOT_SOUND).into(), volume: 1.0, pitch, position: shooter.body.position };
            self.play_footstep(level, &step, state.sound_source(), None);
        }
        Some(projectile)
    }
}

fn mob_arrow(id: i32, position: [f64; 3], (weapon, projectile, place): (&ItemStack, &ItemStack, &Level), (uuid, shooter): (u128, i32)) -> Option<Entity> {
    let kind = ArrowKind::of_item(projectile.item).unwrap_or(ArrowKind::Arrow);
    let mut entity = create_entity(kind.entity(), id)?;
    entity.body.position = position;
    let item = projectile.clone();
    let intangible = item.component(INTANGIBLE).is_some();
    let pierce = (weapon_value(weapon, PIERCING, &item_scene(projectile.item), &mut tool_checks(place, projectile), 0.0) as i32).max(0);
    let Entity { data, behavior, .. } = &mut entity;
    if let Behavior::Arrow(state) = behavior {
        state.set_item(data, &item);
        state.pick_up_components(&item);
        if intangible {
            state.pickup = Pickup::CreativeOnly;
        }
        state.owner = Some(uuid);
        state.owner_id = Some(shooter);
        state.weapon = Some(weapon.clone());
        state.hit_sound = HIT_SOUND.to_owned();
    }
    if pierce > 0 {
        set_pierce_level(data, pierce as u8);
    }
    Some(entity)
}
