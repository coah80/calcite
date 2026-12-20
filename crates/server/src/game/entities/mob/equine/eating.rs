use calcite_data::GameEvent;
use calcite_items::ItemStack;
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::ageable::Ageable;
use super::super::interact::{Interactor, held_is};
use super::super::living::{health, set_health};
use super::super::mob_mut;
use super::steed::tamed;
use super::{Breed, breed_of, steed_mut};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vibration_source;
use crate::game::play::body::Footstep;
use crate::world::game_events::Context;


const LOVE_EVENT: u8 = 18;
const EAT_EVENT: &str = "minecraft:eat";
const EAT_VOLUME: f32 = 1.0;
const EAT_PITCH_SPREAD: f32 = 0.2;
const CAMEL_HEAL: f32 = 2.0;
const CAMEL_AGE_UP: i32 = 10;

struct Meal {
    heal: f32,
    age_up: i32,
    temper: i32,
    loves: bool,
}

const MEALS: &[(&str, Meal)] = &[
    ("minecraft:wheat", Meal { heal: 2.0, age_up: 20, temper: 3, loves: false }),
    ("minecraft:sugar", Meal { heal: 1.0, age_up: 30, temper: 3, loves: false }),
    ("minecraft:hay_block", Meal { heal: 20.0, age_up: 180, temper: 0, loves: false }),
    ("minecraft:apple", Meal { heal: 3.0, age_up: 60, temper: 3, loves: false }),
    ("minecraft:red_mushroom", Meal { heal: 3.0, age_up: 0, temper: 3, loves: false }),
    ("minecraft:carrot", Meal { heal: 3.0, age_up: 60, temper: 3, loves: false }),
    ("minecraft:golden_carrot", Meal { heal: 4.0, age_up: 60, temper: 5, loves: true }),
    ("minecraft:golden_apple", Meal { heal: 10.0, age_up: 240, temper: 10, loves: true }),
    ("minecraft:enchanted_golden_apple", Meal { heal: 10.0, age_up: 240, temper: 10, loves: true }),
];
const NOTHING: Meal = Meal { heal: 0.0, age_up: 0, temper: 0, loves: false };
const LLAMA_MEALS: &[(&str, Meal)] = &[
    ("minecraft:wheat", Meal { heal: 2.0, age_up: 10, temper: 3, loves: false }),
    ("minecraft:hay_block", Meal { heal: 10.0, age_up: 90, temper: 6, loves: true }),
];

fn meal(breed: Breed, stack: &ItemStack) -> &'static Meal {
    let meals = if breed.llama() { LLAMA_MEALS } else { MEALS };
    meals.iter().find(|(item, _)| held_is(stack, item)).map_or(&NOTHING, |(_, meal)| meal)
}

fn fall_in_love(entity: &mut Entity, player: &Interactor, effects: &mut Vec<Effect>) -> bool {
    let id = entity.id;
    let Some(animal) = mob_mut(&mut entity.behavior).kind.animal_mut() else {
        return false;
    };
    if animal.ageable.age != 0 || animal.in_love > 0 {
        return false;
    }
    player.fall_in_love(animal);
    effects.push(Effect::ToTrackers(play::entity_event(id, LOVE_EVENT)));
    true
}

fn heal(entity: &mut Entity, amount: f32) -> bool {
    let Entity { data, behavior, .. } = entity;
    let living = &mob_mut(behavior).living;
    let current = health(data);
    if current >= living.max_health() || amount <= 0.0 {
        return false;
    }
    if current > 0.0 {
        set_health(data, living, current + amount);
    }
    true
}

fn age_up(entity: &mut Entity, seconds: i32) -> bool {
    let was_baby = mob_mut(&mut entity.behavior).baby();
    if !was_baby || seconds <= 0 || Ageable::age_locked(&entity.data) {
        return false;
    }
    for _ in 0..3 {
        entity.random.next_double();
    }
    let Entity { data, behavior, .. } = entity;
    if let Some(ageable) = mob_mut(behavior).kind.ageable_mut() {
        ageable.age_up(data, seconds, false);
    }
    true
}

fn eating_sound(entity: &mut Entity, breed: Breed, effects: &mut Vec<Effect>) {
    if entity.data.boolean(SILENT) {
        return;
    }
    let baby = mob_mut(&mut entity.behavior).baby();
    let Some(sound) = breed.eating_sound(baby) else {
        return;
    };
    let pitch = 1.0 + (entity.random.next_float() - entity.random.next_float()) * EAT_PITCH_SPREAD;
    let source = mob_mut(&mut entity.behavior).sound_source();
    let step = Footstep { sound: sound.into(), volume: EAT_VOLUME, pitch, position: entity.body.position };
    effects.push(Effect::Sound(step, source));
}

fn camel_eating(entity: &mut Entity, player: &Interactor, breed: Breed, effects: &mut Vec<Effect>) -> bool {
    let healed = heal(entity, CAMEL_HEAL);
    let loved = breed != Breed::CamelHusk && fall_in_love(entity, player, effects);
    let aged = age_up(entity, CAMEL_AGE_UP);
    if !healed && !loved && !aged {
        return false;
    }
    eating_sound(entity, breed, effects);
    let context = Context::of(Some(vibration_source(entity)), None);
    effects.push(Effect::GameEvent(GameEvent::named(EAT_EVENT), entity.body.position, context));
    true
}

pub fn handle_eating(entity: &mut Entity, player: &Interactor, effects: &mut Vec<Effect>) -> bool {
    let breed = breed_of(entity);
    if breed.camel() {
        return camel_eating(entity, player, breed, effects);
    }
    let meal = meal(breed, player.held);
    let mut used = meal.loves && tamed(&entity.data) && fall_in_love(entity, player, effects);
    used |= heal(entity, meal.heal);
    used |= age_up(entity, meal.age_up);
    let tame = tamed(&entity.data);
    let steed = steed_mut(entity);
    let max = breed.max_temper();
    if meal.temper > 0 && (used || !tame) && steed.temper < max {
        steed.modify_temper(meal.temper, max);
        used = true;
    }
    if used && breed.llama() {
        eating_sound(entity, breed, effects);
    } else if used {
        let Entity { data, behavior, .. } = entity;
        super::steed_of(behavior).open_mouth(data);
        eating_sound(entity, breed, effects);
        let context = Context::of(Some(vibration_source(entity)), None);
        effects.push(Effect::GameEvent(GameEvent::named(EAT_EVENT), entity.body.position, context));
    }
    used
}

pub fn fed_food(entity: &mut Entity, player: &Interactor, effects: &mut Vec<Effect>) -> bool {
    let grew = mob_mut(&mut entity.behavior).baby();
    let used = handle_eating(entity, player, effects);
    effects.extend(super::super::grew_up(entity, grew));
    used
}
