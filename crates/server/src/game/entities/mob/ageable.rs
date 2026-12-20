use calcite_data::entity_data_ids::{AGEABLE_MOB_AGE_LOCKED, AGEABLE_MOB_DATA_BABY_ID};
use calcite_data::BlockState;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use calcite_items::ItemStack;

use super::hurt::in_entity_tag;
use super::interact::held_is;
use super::voice::sound_id;
use crate::game::entities::data::SynchedData;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::PLAYERS;
use crate::game::spawning::SpawnView;

const LOVE_PARTICLE_PERIOD: i32 = 10;
const LOVE_PARTICLE_GAUSSIANS: usize = 3;
const LOVE_PARTICLE_DOUBLES: usize = 3;
const TICKS_PER_SECOND: i32 = 20;
const FORCED_AGE_TICKS: i32 = 40;
const FORCED_AGE_PARTICLE_PERIOD: i32 = 4;
const FORCED_AGE_PARTICLE_LIFT: f64 = 0.5;
pub const DEFAULT_BABY_SCALE: f32 = 0.5;
const AGE_LOCK_PARTICLE_PERIOD: i32 = 2;
const AGE_LOCK_SPREAD: f64 = 0.2;
const AGE_LOCK_LIFT: f32 = 0.2;
const HAPPY_VILLAGER: &str = "minecraft:happy_villager";
const PAUSE_MOB_GROWTH: &str = "minecraft:pause_mob_growth";
const RESET_MOB_GROWTH: &str = "minecraft:reset_mob_growth";
const ITEM_REGISTRY: &str = "minecraft:item";
const GRASS_BLOCK: &str = "minecraft:grass_block";
const FAVORITE_VALUE: f32 = 10.0;
const GOLDEN_DANDELION: &str = "minecraft:golden_dandelion";
const CANNOT_BE_AGE_LOCKED: &str = "minecraft:cannot_be_age_locked";
const GOLDEN_DANDELION_USE: &str = "minecraft:item.golden_dandelion.use";
const GOLDEN_DANDELION_UNUSE: &str = "minecraft:item.golden_dandelion.unuse";
const AGE_LOCK_VOLUME: f32 = 1.0;
const AGE_LOCK_PITCH: f32 = 1.0;
pub const AGE_LOCK_PARTICLE_TICKS: i32 = 40;
const BABY_START_AGE: i32 = -24000;

const FEEDING_SPEED_UP: f32 = 0.1;

pub fn feeding_seconds(ticks_until_adult: i32) -> i32 {
    ((ticks_until_adult / TICKS_PER_SECOND) as f32 * FEEDING_SPEED_UP) as i32
}

pub fn baby_start_age(kind: usize) -> i32 {
    if calcite_data::entity_types()[kind].name == super::sniffer::SNIFFER { super::sniffer::BABY_START_AGE } else { BABY_START_AGE }
}

pub struct Spot {
    pub position: [f64; 3],
    pub width: f32,
    pub height: f32,
}

impl Spot {
    fn random_xz(&self, random: &mut LegacyRandom) -> f64 {
        (2.0 * random.next_double() - 1.0) * f64::from(self.width)
    }

    fn around(&self, random: &mut LegacyRandom, y: impl FnOnce(&mut LegacyRandom) -> f64) -> [f64; 3] {
        let [x, _, z] = self.position;
        let x = x + self.random_xz(random);
        let y = y(random);
        [x, y, z + self.random_xz(random)]
    }
}

#[derive(Default)]
pub struct Ageable {
    pub age: i32,
    pub forced_age: i32,
    pub forced_age_timer: i32,
    pub age_lock_particle_timer: i32,
    pub never_baby: bool,
    pub never_grows: bool,
}

impl Ageable {
    pub fn grows(&self) -> bool {
        !self.never_baby && !self.never_grows
    }

    pub fn age_locked(data: &SynchedData) -> bool {
        data.boolean(AGEABLE_MOB_AGE_LOCKED)
    }

    pub fn set_age_locked(data: &mut SynchedData, locked: bool) {
        data.set(AGEABLE_MOB_AGE_LOCKED, EntityValue::Bool(locked));
    }

    pub fn set_age(&mut self, data: &mut SynchedData, age: i32) {
        let old = self.age;
        self.age = age;
        if old < 0 && age >= 0 || old >= 0 && age < 0 {
            data.set(AGEABLE_MOB_DATA_BABY_ID, EntityValue::Bool(age < 0));
        }
    }

    pub fn age_up(&mut self, data: &mut SynchedData, seconds: i32, forced: bool) {
        let old = self.age;
        let age = old.wrapping_add(seconds.wrapping_mul(TICKS_PER_SECOND)).min(0);
        self.set_age(data, age);
        if forced {
            self.forced_age = self.forced_age.wrapping_add(age.wrapping_sub(old));
            if self.forced_age_timer == 0 {
                self.forced_age_timer = FORCED_AGE_TICKS;
            }
        }
        if self.age == 0 {
            let forced_age = self.forced_age;
            self.set_age(data, forced_age);
        }
    }

    pub fn ai_step(&mut self, data: &mut SynchedData, random: &mut LegacyRandom, alive: bool, spot: &Spot) -> Vec<(&'static str, [f64; 3])> {
        let mut particles = Vec::new();
        let height = f64::from(spot.height);
        if self.forced_age_timer > 0 {
            if self.forced_age_timer % FORCED_AGE_PARTICLE_PERIOD == 0 {
                let at = spot.around(random, |random| spot.position[1] + height * random.next_double() + FORCED_AGE_PARTICLE_LIFT);
                particles.push((HAPPY_VILLAGER, at));
            }
            self.forced_age_timer -= 1;
        }
        if alive {
            let age = self.age;
            if age < 0 && self.grows() && !Ageable::age_locked(data) {
                self.set_age(data, age + 1);
            } else if age > 0 {
                self.set_age(data, age - 1);
            }
        }
        particles.extend(age_lock_particle(&mut self.age_lock_particle_timer, Ageable::age_locked(data), random, spot));
        particles
    }
}

pub fn age_lock_particle(timer: &mut i32, locked: bool, random: &mut LegacyRandom, spot: &Spot) -> Option<(&'static str, [f64; 3])> {
    if *timer <= 0 {
        return None;
    }
    let mut particle = None;
    if *timer % AGE_LOCK_PARTICLE_PERIOD == 0 {
        let height = f64::from(spot.height);
        let lift = if locked { AGE_LOCK_LIFT } else { 0.0 };
        let at = spot.around(random, |random| spot.position[1] + height * ((2.0 * random.next_double() - 1.0) * AGE_LOCK_SPREAD) + height + f64::from(lift));
        particle = Some((if locked { PAUSE_MOB_GROWTH } else { RESET_MOB_GROWTH }, at));
    }
    *timer -= 1;
    particle
}

pub fn can_use_golden_dandelion(stack: &ItemStack, baby: bool, cooldown: i32, kind: usize) -> bool {
    held_is(stack, GOLDEN_DANDELION) && baby && cooldown == 0 && !in_entity_tag(kind, CANNOT_BE_AGE_LOCKED)
}

pub fn lock_age_with_dandelion(entity: &mut super::super::entity::Entity, held: &ItemStack) -> Option<super::interact::Interacted> {
    let kind = entity.kind;
    let position = entity.body.position;
    let silent = entity.silent();
    let super::super::entity::Entity { data, behavior, .. } = entity;
    let mob = super::mob_mut(behavior);
    let baby = mob.baby();
    let ageable = mob.kind.ageable_mut()?;
    if !can_use_golden_dandelion(held, baby, ageable.age_lock_particle_timer, kind) {
        return None;
    }
    let locked = !Ageable::age_locked(data);
    Ageable::set_age_locked(data, locked);
    ageable.set_age(data, baby_start_age(kind));
    ageable.age_lock_particle_timer = AGE_LOCK_PARTICLE_TICKS;
    if locked {
        mob.persistence_required = true;
    }
    let effects = age_lock_sound(locked, position, silent).into_iter().collect();
    Some(super::interact::Interacted { swing: Some(super::interact::Swing::Predicted), held: super::interact::Held::Consumed, effects })
}

pub fn age_lock_sound(locked: bool, [x, y, z]: [f64; 3], silent: bool) -> Option<Effect> {
    if silent {
        return None;
    }
    let sound = sound_id(if locked { GOLDEN_DANDELION_USE } else { GOLDEN_DANDELION_UNUSE });
    let position = [x.floor() + 0.5, y.floor() + 0.5, z.floor() + 0.5];
    Some(Effect::Sound(Footstep { sound: sound.into(), volume: AGE_LOCK_VOLUME, pitch: AGE_LOCK_PITCH, position }, PLAYERS))
}

#[derive(Default)]
pub struct Animal {
    pub ageable: Ageable,
    pub in_love: i32,
    pub love_cause: Option<u128>,
    pub bred_with: Option<Box<calcite_items::ItemStack>>,
}

impl Animal {
    pub fn is_in_love(&self) -> bool {
        self.in_love > 0
    }

    pub fn ai_step(&mut self, data: &mut SynchedData, random: &mut LegacyRandom, alive: bool, spot: &Spot) -> Vec<(&'static str, [f64; 3])> {
        let particles = self.ageable.ai_step(data, random, alive, spot);
        if self.ageable.age != 0 {
            self.in_love = 0;
        }
        if self.in_love > 0 {
            self.in_love -= 1;
            if self.in_love % LOVE_PARTICLE_PERIOD == 0 {
                for _ in 0..LOVE_PARTICLE_GAUSSIANS {
                    random.next_gaussian();
                }
                draw_doubles(random, LOVE_PARTICLE_DOUBLES);
            }
        }
        particles
    }

    pub fn custom_server_ai_step(&mut self) {
        if self.ageable.age != 0 {
            self.in_love = 0;
        }
    }
}

fn draw_doubles(random: &mut LegacyRandom, count: usize) {
    for _ in 0..count {
        random.next_double();
    }
}

pub fn in_item_tag(item: u32, tag: &str) -> bool {
    calcite_data::tagged(ITEM_REGISTRY, tag, item)
}

pub fn walk_target_on(level: &dyn SpawnView, [x, y, z]: [i32; 3], favorite: &str) -> f32 {
    let below: BlockState = level.block([x, y - 1, z]);
    if below.block().name() == favorite {
        return FAVORITE_VALUE;
    }
    level.pathfinding_cost_from_light([x, y, z])
}

pub fn walk_target_value(level: &dyn SpawnView, block: [i32; 3]) -> f32 {
    walk_target_on(level, block, GRASS_BLOCK)
}
