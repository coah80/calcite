mod block_impact;
pub mod bullet;
pub mod can_break;
mod deflection;
mod flight;
mod hatch;
mod hurting;
mod impact;
mod pearl;
mod potion;
pub mod rocket;
mod spit;
mod throws;
#[cfg(test)]
mod parity;

use calcite_data::entity_data_ids::{THROWABLE_ITEM_PROJECTILE_DATA_ITEM_STACK, WITHER_SKULL_DATA_DANGEROUS};
use calcite_data::{DataDefault, entity_data_layout};
use calcite_items::ItemStack;
use calcite_nbt::Tag;
use calcite_physics::{CollidingEntity, CollisionContext, HitResult};
use calcite_protocol::play::EntityValue;

use super::data::{SynchedData, default_stack};
use super::load_codecs::uuid;
use crate::game::value_input::Input;
use super::shot;
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::item::encoded;
use super::tick::Effect;
use crate::physics::{Aabb, Dimensions};

pub use block_impact::{BlockImpact, block_impact};
pub use deflection::{NewOwner, WIND_CHARGE_NO_DEFLECT_TICKS, aim_deflect, deflect_back, deflected, redirectable, redirected_entity, set_owner};
pub use flight::{Airspace, Candidate, Hit, Party, PathHit, Spread, Struck, aim, clip_including_border, heading, hit_on_move, hits_on_path, left_party, nearest_hit, margin, movement_to_shoot, normalize, turned, with_source_movement};
pub use hatch::{Hatch, hatchlings};
pub use impact::{Impact, impacts};
pub use pearl::{PEARL_TICKET_RADIUS, pearl_ticket_due};
pub use potion::{Splash, box_distance_squared, brew, splash_area, splash_scale, splashed, with_effect_added, within_splash};
pub use rocket::{Rocket, RocketBlast};
pub use spit::tick as tick_spit;
pub use throws::{Throw, burst, check as check_throws, dispensed_of, rocket as rocket_tuning, throw_for_entity, throw_of};

const GRAVITY: f64 = 0.03;
const HEAVY_GRAVITY: f64 = 0.07;
const POTION_GRAVITY: f64 = 0.05;
const AIR_DRAG: f32 = 0.99;
const WATER_INERTIA: f32 = 0.8;
const ITEM: u8 = THROWABLE_ITEM_PROJECTILE_DATA_ITEM_STACK;
const ACCELERATION: &str = "acceleration_power";
const LOADED_ACCELERATION: f64 = 0.1;
const WIND_CHARGE_DROP: f32 = 0.15;
const WIND_INERTIA: f64 = 1.0;
const HURTING_INERTIA: f64 = 0.949_999_988_079_071;
const HURTING_WATER_INERTIA: f64 = 0.800_000_011_920_929;
const DANGEROUS_SKULL_INERTIA: f64 = 0.73_f32 as f64;
const DANGEROUS: u8 = WITHER_SKULL_DATA_DANGEROUS;
const DANGEROUS_TAG: &str = "dangerous";
const EXPLOSION_POWER: &str = "ExplosionPower";
const DEFAULT_EXPLOSION_POWER: i8 = 1;
const ROCKET_ITEM: &str = "minecraft:firework_rocket";
const END_CRYSTAL: &str = "minecraft:end_crystal";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Throwable {
    Snowball,
    IceBall,
    Egg,
    EnderPearl,
    ExperienceBottle,
    SplashPotion,
    LingeringPotion,
    WindCharge,
    BreezeWindCharge,
    FireworkRocket,
    SmallFireball,
    LargeFireball,
    DragonFireball,
    LlamaSpit,
    WitherSkull,
    ShulkerBullet,
}

const THROWABLES: [(Throwable, &str); 16] = [
    (Throwable::Snowball, "minecraft:snowball"),
    (Throwable::IceBall, "minecraft:ice_ball"),
    (Throwable::Egg, "minecraft:egg"),
    (Throwable::EnderPearl, "minecraft:ender_pearl"),
    (Throwable::ExperienceBottle, "minecraft:experience_bottle"),
    (Throwable::SplashPotion, "minecraft:splash_potion"),
    (Throwable::LingeringPotion, "minecraft:lingering_potion"),
    (Throwable::WindCharge, "minecraft:wind_charge"),
    (Throwable::BreezeWindCharge, "minecraft:breeze_wind_charge"),
    (Throwable::FireworkRocket, "minecraft:firework_rocket"),
    (Throwable::SmallFireball, "minecraft:small_fireball"),
    (Throwable::LargeFireball, "minecraft:fireball"),
    (Throwable::DragonFireball, "minecraft:dragon_fireball"),
    (Throwable::LlamaSpit, "minecraft:llama_spit"),
    (Throwable::WitherSkull, "minecraft:wither_skull"),
    (Throwable::ShulkerBullet, "minecraft:shulker_bullet"),
];

impl Throwable {
    pub fn of(name: &str) -> Option<Throwable> {
        THROWABLES.iter().find(|(_, candidate)| *candidate == name).map(|(throwable, _)| *throwable)
    }

    #[cfg(test)]
    pub fn name(self) -> &'static str {
        THROWABLES.iter().find(|(throwable, _)| *throwable == self).map_or("", |(_, name)| name)
    }

    pub fn gravity(self) -> f64 {
        match self {
            Throwable::ExperienceBottle => HEAVY_GRAVITY,
            Throwable::SplashPotion | Throwable::LingeringPotion => POTION_GRAVITY,
            Throwable::FireworkRocket
            | Throwable::WindCharge
            | Throwable::BreezeWindCharge
            | Throwable::SmallFireball
            | Throwable::LargeFireball
            | Throwable::DragonFireball
            | Throwable::WitherSkull => 0.0,
            Throwable::Snowball | Throwable::IceBall | Throwable::Egg | Throwable::EnderPearl => GRAVITY,
            Throwable::LlamaSpit => spit::GRAVITY,
            Throwable::ShulkerBullet => bullet::GRAVITY,
        }
    }

    pub fn accelerates(self) -> bool {
        self.wind_charge() || matches!(self, Throwable::SmallFireball | Throwable::LargeFireball | Throwable::DragonFireball | Throwable::WitherSkull)
    }

    pub fn thrown(self) -> bool {
        matches!(self, Throwable::Snowball | Throwable::IceBall | Throwable::Egg | Throwable::EnderPearl | Throwable::ExperienceBottle | Throwable::SplashPotion | Throwable::LingeringPotion)
    }

    pub fn ball(self) -> bool {
        matches!(self, Throwable::Snowball | Throwable::IceBall)
    }

    pub fn wind_charge(self) -> bool {
        matches!(self, Throwable::WindCharge | Throwable::BreezeWindCharge)
    }

    fn initial_acceleration(self) -> f64 {
        if self.accelerates() && !self.wind_charge() { LOADED_ACCELERATION } else { 0.0 }
    }

    pub fn never_burns(self) -> bool {
        matches!(self, Throwable::WitherSkull | Throwable::ShulkerBullet)
    }

    pub fn fireball(self) -> bool {
        matches!(self, Throwable::SmallFireball | Throwable::LargeFireball)
    }

    fn holds_item(self) -> bool {
        !matches!(self, Throwable::LlamaSpit | Throwable::ShulkerBullet) && (!self.accelerates() || self.fireball())
    }

    fn inertia(self, in_water: bool, dangerous: bool) -> f64 {
        match self {
            Throwable::WindCharge | Throwable::BreezeWindCharge => WIND_INERTIA,
            _ if in_water => HURTING_WATER_INERTIA,
            Throwable::WitherSkull if dangerous => DANGEROUS_SKULL_INERTIA,
            _ => HURTING_INERTIA,
        }
    }

    pub fn bounding_box(self, [x, y, z]: [f64; 3], size: Dimensions) -> Aabb {
        if !self.wind_charge() {
            return size.area([x, y, z]);
        }
        let half = f64::from(size.width / 2.0);
        let bottom = y - f64::from(WIND_CHARGE_DROP);
        Aabb::new([x - half, bottom, z - half], [x + half, bottom + f64::from(size.height), z + half])
    }
}

pub fn shields_wind_charges(kind: usize) -> bool {
    let name = calcite_data::entity_types()[kind].name;
    name == END_CRYSTAL || Throwable::of(name).is_some_and(Throwable::wind_charge)
}

pub struct Landing<T> {
    pub hit: Hit<T>,
    pub from: [f64; 3],
}

pub struct ProjectileState {
    pub throwable: Throwable,
    pub owner: Option<u128>,
    pub owner_id: Option<i32>,
    pub left_owner: bool,
    pub has_been_shot: bool,
    pub item: Option<ItemStack>,
    pub acceleration: f64,
    pub ticket_timer: i64,
    pub rocket: Option<Rocket>,
    pub no_deflect_ticks: i32,
    pub can_break: Option<calcite_items::Value>,
    pub explosion_power: i8,
    pub bullet: Option<bullet::Bullet>,
    pub last_deflected_by: Option<Member>,
}

impl ProjectileState {
    pub fn new(throwable: Throwable, kind: usize) -> Option<(ProjectileState, SynchedData)> {
        let data = SynchedData::of_type(kind)?;
        let item = if throwable.holds_item() { Some(default_item(kind)?) } else { None };
        let state = ProjectileState {
            throwable,
            owner: None,
            owner_id: None,
            left_owner: false,
            has_been_shot: false,
            item,
            acceleration: throwable.initial_acceleration(),
            ticket_timer: 0,
            rocket: (throwable == Throwable::FireworkRocket).then(Rocket::default),
            no_deflect_ticks: if throwable == Throwable::WindCharge { WIND_CHARGE_NO_DEFLECT_TICKS } else { 0 },
            can_break: None,
            explosion_power: DEFAULT_EXPLOSION_POWER,
            bullet: (throwable == Throwable::ShulkerBullet).then(bullet::Bullet::default),
            last_deflected_by: None,
        };
        Some((state, data))
    }

    pub fn set_item(&mut self, data: &mut SynchedData, stack: &ItemStack) {
        if self.item.is_none() {
            return;
        }
        let mut single = stack.clone();
        single.count = 1;
        data.set(ITEM, EntityValue::Item(encoded(&single)));
        self.item = Some(single);
    }

    pub fn set_fireball_item(&mut self, data: &mut SynchedData, kind: usize, stack: &ItemStack) {
        match default_item(kind).filter(|_| stack.is_empty()) {
            Some(default) => self.set_item(data, &default),
            None => self.set_item(data, stack),
        }
    }

    pub fn load(&mut self, input: &mut Input, kind: usize, data: &mut SynchedData) {
        self.owner = input.read("Owner", uuid);
        self.owner_id = None;
        self.left_owner = input.boolean_or("LeftOwner", false);
        self.has_been_shot = input.boolean_or("HasBeenShot", false);
        self.can_break = can_break::load(input.tag);
        if let Some(bullet) = &mut self.bullet {
            bullet.load(input);
            return;
        }
        if self.throwable.accelerates() {
            self.acceleration = input.double_or(ACCELERATION, LOADED_ACCELERATION);
            if self.throwable == Throwable::WitherSkull {
                data.set(DANGEROUS, EntityValue::Bool(input.boolean_or(DANGEROUS_TAG, false)));
            }
            if !self.throwable.fireball() {
                return;
            }
        }
        if let Some(rocket) = &mut self.rocket {
            if let Some(stack) = rocket.load(input, data).or_else(|| default_stack(ROCKET_ITEM)) {
                rocket::hold(self, data, stack);
            }
            return;
        }
        if let Some(stack) = input.read("Item", ItemStack::decode_reported).or_else(|| default_item(kind)) {
            self.set_item(data, &stack);
        }
        if self.throwable == Throwable::LargeFireball {
            self.explosion_power = input.byte_or(EXPLOSION_POWER, DEFAULT_EXPLOSION_POWER);
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(owner) = self.owner {
            put("Owner", Tag::from_uuid(owner));
        }
        if self.left_owner {
            put("LeftOwner", Tag::Byte(1));
        }
        put("HasBeenShot", Tag::Byte(i8::from(self.has_been_shot)));
        can_break::save(self.can_break.as_ref(), put);
        if let Some(bullet) = &self.bullet {
            bullet.save(put);
            return;
        }
        if let Some(rocket) = &self.rocket {
            rocket.save(data, self.item.as_ref(), put);
            return;
        }
        if self.throwable.accelerates() {
            put(ACCELERATION, Tag::Double(self.acceleration));
        }
        if self.throwable == Throwable::WitherSkull {
            put(DANGEROUS_TAG, Tag::Byte(i8::from(dangerous(data))));
        }
        if self.throwable == Throwable::LargeFireball {
            put(EXPLOSION_POWER, Tag::Byte(self.explosion_power));
        }
        if let Some(item) = &self.item {
            put("Item", item.encode());
        }
    }
}

pub fn dangerous(data: &SynchedData) -> bool {
    data.boolean(DANGEROUS)
}

fn default_item(kind: usize) -> Option<ItemStack> {
    match entity_data_layout(kind).get(usize::from(ITEM)).map(|slot| slot.default) {
        Some(DataDefault::Item(name)) => default_stack(name),
        _ => None,
    }
}

fn state_of(entity: &Entity) -> &ProjectileState {
    match &entity.behavior {
        Behavior::Projectile(projectile) => projectile,
        _ => unreachable!("only projectiles fly as projectiles"),
    }
}

fn state(entity: &mut Entity) -> &mut ProjectileState {
    match &mut entity.behavior {
        Behavior::Projectile(projectile) => projectile,
        _ => unreachable!("only projectiles fly as projectiles"),
    }
}

pub fn shoot(entity: &mut Entity, direction: [f64; 3], power: f32, uncertainty: f32) {
    let movement = movement_to_shoot(direction, power, uncertainty, &mut entity.random);
    entity.body.delta = movement;
    entity.body.needs_sync = true;
    entity.body.rotation = heading(movement);
}

pub fn collision_context(entity: &Entity) -> CollisionContext {
    let colliding = CollidingEntity {
        fall_distance: entity.body.fall_distance,
        ..CollidingEntity::new()
    };
    CollisionContext::of(colliding, false, entity.body.position[1], None)
}

pub fn tick<A: Airspace>(entity: &mut Entity, airspace: &A, owner: Option<&Party<A::Target>>, effects: &mut Vec<Effect>) -> Option<Landing<A::Target>> {
    if state(entity).throwable.accelerates() {
        let landing = hurting::tick(entity, airspace, owner, effects);
        deflection::count_down(entity);
        return landing;
    }
    if entity.first_tick
        && let Some(world) = airspace.world()
    {
        entity.inside_bubble_columns(world, effects);
    }
    let default_gravity = state(entity).throwable.gravity();
    let gravity = entity.gravity(default_gravity);
    entity.apply_gravity(gravity);
    let inertia = if entity.in_water() { WATER_INERTIA } else { AIR_DRAG };
    entity.body.delta = entity.body.delta.map(|axis| axis * f64::from(inertia));
    let left_owner = state(entity).left_owner;
    let owner_root = owner.map(|party| party.root);
    let can_hit = |candidate: &Candidate<A::Target>| left_owner || owner_root.is_none_or(|root| root != candidate.root);
    let (position, delta) = (entity.body.position, entity.body.delta);
    let area = entity.bounding_box();
    let context = collision_context(entity);
    let hit = flight::hit_on_move(airspace, (position, delta), &area, flight::margin(entity.tick_count), &context, can_hit);
    entity.body.position = match &hit {
        HitResult::Miss(_) => [0, 1, 2].map(|axis| position[axis] + delta[axis]),
        hit => hit.location(),
    };
    entity.body.rotation = flight::turned(entity.body.rotation, delta);
    if let Some((world, level)) = airspace.world() {
        entity.apply_block_effects(world, level, position, effects);
    }
    let moved = entity.bounding_box();
    if !state(entity).has_been_shot {
        let owner = state(entity).owner;
        effects.push(shot(entity, owner));
    }
    let projectile = state(entity);
    projectile.has_been_shot = true;
    if !projectile.left_owner {
        projectile.left_owner = flight::left_party(owner, &moved, delta);
    }
    entity.base_tick(airspace.level(), effects);
    (flight::lands(&hit, airspace.level()) && !entity.removed).then_some(Landing { hit, from: position })
}
