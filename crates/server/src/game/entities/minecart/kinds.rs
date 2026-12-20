use calcite_math::JavaFloat;
use calcite_data::damage_tags::{IS_EXPLOSION, IS_FIRE};

use crate::game::value_input::Input;
use calcite_data::entity_data_ids::MINECART_FURNACE_DATA_ID_FUEL;
use calcite_data::game_rule_ids::COMMAND_BLOCKS_WORK;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::{CartAround, CartKind, MinecartState, command, state, state_mut};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::mob::{Held, Interacted, Interactor, Swing};
use crate::game::entities::tick::Effect;
use crate::game::entities::vehicle::{self, VehicleHurt};
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::body::Footstep;
use crate::game::play::DamageSource;
use crate::game::sounds::sound_id;
use crate::world::explosion::Calculator;

const FUEL: u8 = MINECART_FURNACE_DATA_ID_FUEL;
const FUEL_PER_ITEM: i32 = 3600;
const MAX_FUEL: i32 = 32000;
const FUEL_TAG: &str = "minecraft:furnace_minecart_fuel";
const ITEM_TAGS: &str = "minecraft:item";
const UNLIT: i32 = -1;
const PRIMED_FUSE: i32 = 80;
const RANDOM_FUSE: i32 = 20;
const PRIME_EVENT: u8 = 70;
const DEFAULT_POWER: f32 = 4.0;
const DEFAULT_SPEED_FACTOR: f32 = 1.0;
const MAX_FACTOR: f32 = 128.0;
const MAX_SPEED: f64 = 5.0;
const SPEED_SCALE: f64 = 1.5;
const MOVING_SPEED: f32 = 0.01;
const FALL_BLAST: f64 = 3.0;
const FALL_SCALE: f64 = 10.0;
const ACTIVATED_DAMAGE: f32 = 50.0;
const ACTIVATED_HURT_TIME: i32 = 10;
const SMOKE_CHANCE: i32 = 4;
const PRIMED_SOUND: &str = "minecraft:entity.tnt.primed";
const BLOCKS: i32 = 4;

#[derive(Clone, Copy)]
pub struct Fuse {
    pub ticks: i32,
    pub power: f32,
    pub speed_factor: f32,
    pub ignited_by: Option<Option<u128>>,
}

impl Fuse {
    pub fn new() -> Fuse {
        Fuse { ticks: UNLIT, power: DEFAULT_POWER, speed_factor: DEFAULT_SPEED_FACTOR, ignited_by: None }
    }

    pub fn primed(&self) -> bool {
        self.ticks > UNLIT
    }
}

pub fn load(cart: &mut MinecartState, input: &mut Input) {
    if let Some(cargo) = cart.cargo.as_mut() {
        cargo.load(input);
    }
    match cart.kind {
        CartKind::Furnace => {
            let push_x = input.double_or("PushX", 0.0);
            let push_z = input.double_or("PushZ", 0.0);
            cart.push = [push_x, 0.0, push_z];
            cart.fuel = i32::from(input.short_or("Fuel", 0));
        }
        CartKind::Tnt => {
            cart.fuse.ticks = input.int_or("fuse", UNLIT);
            cart.fuse.power = input.float_or("explosion_power", DEFAULT_POWER).java_clamp(0.0, MAX_FACTOR);
            cart.fuse.speed_factor = input.float_or("explosion_speed_factor", DEFAULT_SPEED_FACTOR).java_clamp(0.0, MAX_FACTOR);
        }
        CartKind::Hopper => cart.enabled = input.boolean_or("Enabled", true),
        CartKind::Spawner => cart.spawner = Some(Box::new(cart.spawner.as_deref().cloned().unwrap_or_default().load(input.tag))),
        CartKind::Command => {}
        CartKind::Ride | CartKind::Chest => {}
    }
}

pub fn save(cart: &MinecartState, put: &mut impl FnMut(&str, Tag)) {
    if let Some(cargo) = cart.cargo.as_ref() {
        cargo.save(put);
    }
    match cart.kind {
        CartKind::Furnace => {
            put("PushX", Tag::Double(cart.push[0]));
            put("PushZ", Tag::Double(cart.push[2]));
            put("Fuel", Tag::Short(cart.fuel as i16));
        }
        CartKind::Tnt => {
            put("fuse", Tag::Int(cart.fuse.ticks));
            if cart.fuse.power != DEFAULT_POWER {
                put("explosion_power", Tag::Float(cart.fuse.power));
            }
            if cart.fuse.speed_factor != DEFAULT_SPEED_FACTOR {
                put("explosion_speed_factor", Tag::Float(cart.fuse.speed_factor));
            }
        }
        CartKind::Hopper => put("Enabled", Tag::Byte(i8::from(cart.enabled))),
        CartKind::Spawner => {
            let mut tag = Compound::new();
            if let Some(spawner) = cart.spawner.as_ref() {
                spawner.save(&mut tag);
            }
            for (key, value) in tag.iter() {
                put(key, value.clone());
            }
        }
        CartKind::Command | CartKind::Ride | CartKind::Chest => {}
    }
}

pub fn fuel_interaction(entity: &Entity, player: &Interactor) -> Interacted {
    let fuel = state(entity).map_or(0, |cart| cart.fuel);
    let fuels = calcite_data::tags().get(ITEM_TAGS, FUEL_TAG).is_some_and(|items| items.contains(&player.held.item));
    let accepts = fuels && fuel + FUEL_PER_ITEM <= MAX_FUEL;
    let held = if accepts { Held::Consumed } else { Held::Kept };
    let effects = if accepts { vec![Effect::Fuel(player.position)] } else { Vec::new() };
    Interacted { swing: Some(Swing::Predicted), held, effects }
}

pub fn add_fuel(entity: &mut Entity, from: [f64; 3]) {
    let position = entity.body.position;
    let Some(cart) = state_mut(entity) else {
        return;
    };
    cart.fuel += FUEL_PER_ITEM;
    if cart.fuel > 0 {
        cart.push = [position[0] - from[0], 0.0, position[2] - from[2]];
    }
}

pub fn burn_fuel(entity: &mut Entity) {
    let Some(cart) = state_mut(entity).filter(|cart| cart.furnace()) else {
        return;
    };
    if cart.fuel > 0 {
        cart.fuel -= 1;
    }
    if cart.fuel <= 0 {
        cart.push = [0.0; 3];
    }
    let lit = cart.fuel > 0;
    entity.data.set(FUEL, EntityValue::Bool(lit));
    if lit {
        entity.random.next_int_bounded(SMOKE_CHANCE);
    }
}

pub fn activate(entity: &mut Entity, powered: bool, around: &CartAround, effects: &mut Vec<Effect>) {
    let Some(kind) = state(entity).map(|cart| cart.kind) else {
        return;
    };
    let tnt_explodes = around.tnt_explodes;
    match kind {
        CartKind::Command => {
            let game_time = around.world.data.game_time;
            command::activate(entity, powered, game_time, around.world.rules.boolean(COMMAND_BLOCKS_WORK), effects);
        }
        CartKind::Ride if powered => {
            if !entity.passengers.is_empty() {
                effects.push(Effect::Eject);
            }
            if entity.data.int(vehicle::HURT_TIME) == 0 {
                let direction = entity.data.int(vehicle::HURT_DIR);
                entity.data.set(vehicle::HURT_DIR, EntityValue::Int(-direction));
                entity.data.set(vehicle::HURT_TIME, EntityValue::Int(ACTIVATED_HURT_TIME));
                entity.data.set(vehicle::DAMAGE, EntityValue::Float(ACTIVATED_DAMAGE));
                entity.sync_velocity = true;
            }
        }
        CartKind::Hopper => {
            if let Some(cart) = state_mut(entity) {
                cart.enabled = !powered;
            }
        }
        CartKind::Tnt if powered && tnt_explodes && !state(entity).is_some_and(|cart| cart.fuse.primed()) => prime(entity, None, effects),
        _ => {}
    }
}

pub fn prime(entity: &mut Entity, ignited_by: Option<Option<u128>>, effects: &mut Vec<Effect>) {
    let silent = entity.data.boolean(SILENT);
    let position = entity.body.position;
    let Some(cart) = state_mut(entity) else {
        return;
    };
    cart.fuse.ticks = PRIMED_FUSE;
    if ignited_by.is_some() && cart.fuse.ignited_by.is_none() {
        cart.fuse.ignited_by = ignited_by;
    }
    effects.push(Effect::ToTrackers(calcite_protocol::play::entity_event(entity.id, PRIME_EVENT)));
    if !silent {
        effects.push(Effect::Sound(Footstep { sound: sound_id(PRIMED_SOUND).into(), volume: 1.0, pitch: 1.0, position }, BLOCKS));
    }
}

pub fn tick_fuse(entity: &mut Entity, tnt_explodes: bool, effects: &mut Vec<Effect>) {
    let [x, _, z] = entity.body.delta;
    let Some(cart) = state_mut(entity).filter(|cart| cart.kind == CartKind::Tnt) else {
        return;
    };
    if cart.fuse.ticks > 0 {
        cart.fuse.ticks -= 1;
    } else if cart.fuse.ticks == 0 {
        tnt_blast(entity, x * x + z * z, tnt_explodes, effects);
    }
    let speed = x * x + z * z;
    if entity.body.horizontal_collision() && speed >= f64::from(MOVING_SPEED) {
        tnt_blast(entity, speed, tnt_explodes, effects);
    }
}

pub fn fall_blast(entity: &mut Entity, distance: f64, tnt_explodes: bool, effects: &mut Vec<Effect>) {
    if state(entity).is_some_and(|cart| cart.kind == CartKind::Tnt) && distance >= FALL_BLAST {
        let power = distance / FALL_SCALE;
        tnt_blast(entity, power * power, tnt_explodes, effects);
    }
}

pub fn tnt_blast(entity: &mut Entity, speed_squared: f64, tnt_explodes: bool, effects: &mut Vec<Effect>) {
    let Some(fuse) = state(entity).map(|cart| cart.fuse) else {
        return;
    };
    if !tnt_explodes {
        if fuse.primed() {
            entity.removed = true;
            effects.push(Effect::Discard);
        }
        return;
    }
    let speed = speed_squared.sqrt().min(MAX_SPEED);
    let radius = (f64::from(fuse.power) + f64::from(fuse.speed_factor) * entity.random.next_double() * SPEED_SCALE * speed) as f32;
    effects.push(Effect::Explode(Box::new(Explosion {
        center: entity.body.position,
        radius,
        fire: entity.incendiary.unwrap_or(false),
        interaction: Interaction::Tnt,
        calculator: if fuse.primed() { Calculator::PrimedCart } else { Calculator::Default },
        source: Some(Source::of(entity)),
        owner: fuse.ignited_by.flatten(),
        damage: None,
        silent: entity.data.boolean(SILENT),
        wind: None,
        shaped: None,
    })));
    entity.removed = true;
    effects.push(Effect::Discard);
}

pub fn ignites_tnt(entity: &Entity, source: &DamageSource) -> bool {
    state(entity).is_some_and(|cart| cart.kind == CartKind::Tnt) && source_ignites(source)
}

fn source_ignites(source: &DamageSource) -> bool {
    match source.direct.as_ref().and_then(|direct| direct.projectile_fire) {
        Some(burning) => burning,
        None => source.is(IS_FIRE) || source.is(IS_EXPLOSION),
    }
}

pub fn ignite_by_arrow(entity: &mut Entity, source: &DamageSource, rules: &VehicleHurt, effects: &mut Vec<Effect>) {
    let Some([x, y, z]) = source.burning_arrow else {
        return;
    };
    if state(entity).is_none_or(|cart| cart.kind != CartKind::Tnt) {
        return;
    }
    if let Some(cart) = state_mut(entity) {
        cart.fuse.ignited_by = Some(source.causing.as_ref().map(|causing| causing.uuid));
    }
    tnt_blast(entity, x * x + y * y + z * z, rules.tnt_explodes, effects);
}

pub fn fuse_on_destroy(entity: &mut Entity, source: &DamageSource, rules: &VehicleHurt, effects: &mut Vec<Effect>) -> bool {
    let Some(cart) = state(entity).filter(|cart| cart.kind == CartKind::Tnt) else {
        return false;
    };
    let [x, _, z] = entity.body.delta;
    if !source_ignites(source) && x * x + z * z < f64::from(MOVING_SPEED) {
        return false;
    }
    if !cart.fuse.primed() {
        prime_by(entity, source, rules, effects);
        let ticks = entity.random.next_int_bounded(RANDOM_FUSE) + entity.random.next_int_bounded(RANDOM_FUSE);
        if let Some(cart) = state_mut(entity) {
            cart.fuse.ticks = ticks;
        }
    }
    true
}

fn prime_by(entity: &mut Entity, source: &DamageSource, rules: &VehicleHurt, effects: &mut Vec<Effect>) {
    if !rules.tnt_explodes {
        return;
    }
    prime(entity, Some(source.causing.as_ref().map(|causing| causing.uuid)), effects);
}
