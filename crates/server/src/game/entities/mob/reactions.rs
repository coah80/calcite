use super::{Hit, MobAttack, MobKind, aquatic, axolotl, chicken, fauna, frog, hostile, mob_mut, rabbit, sheep, state};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::game_event;
use crate::game::play::body::Footstep;

const ENTITY_PLACE: &str = "minecraft:entity_place";
const EAT: &str = "minecraft:eat";

pub fn pushed_by_fluid(entity: &Entity) -> bool {
    aquatic::pushed_by_fluid(entity) && super::drowned::pushed_by_fluid(entity) && !fauna::is_turtle(entity) && !frog::is_frog(entity) && !axolotl::is_axolotl(entity) && !super::nautilus::is_nautilus(entity)
}

pub fn hatched(entity: &mut Entity, baby: bool, home: Option<[i32; 3]>, persistent: bool) {
    let Entity { behavior, data, kind, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        return;
    };
    if baby && let Some(ageable) = mob.kind.ageable_mut() {
        ageable.set_age(data, super::ageable::baby_start_age(*kind));
    }
    if let (Some(home), MobKind::Fauna(fauna::Fauna::Turtle(turtle))) = (home, &mut mob.kind) {
        turtle.state.home = home;
    }
    mob.persistence_required |= persistent;
}

pub fn make_baby(entity: &mut Entity) {
    if hostile::is_cube(entity) {
        hostile::set_cube_size(entity, 1, true, &mut Vec::new());
    }
    set_baby(entity, true);
}

pub fn set_baby(entity: &mut Entity, baby: bool) -> bool {
    let Entity { behavior, data, kind, .. } = entity;
    let Behavior::Mob(mob) = behavior else { return false };
    match &mut mob.kind {
        MobKind::Zombie(zombie) => zombie.set_baby(data, &mut mob.living, baby),
        MobKind::Nether(super::nether::Nether::Piglin(piglin)) => piglin.set_baby(baby, data, &mut mob.living.attributes),
        MobKind::Nether(super::nether::Nether::Zoglin(zoglin)) => zoglin.set_baby(baby, data, &mut mob.living.attributes),
        other => {
            let Some(ageable) = other.ageable_mut() else { return false };
            if ageable.never_baby && baby { return false; }
            let age = if baby { super::ageable::baby_start_age(*kind) } else { 0 };
            ageable.set_age(data, age);
        }
    }
    true
}

pub fn set_axolotl_variant(data: &mut SynchedData, id: i32) {
    axolotl::set_variant(data, id);
}

pub fn set_frog_variant(data: &mut SynchedData, id: u32) {
    frog::set_variant_id(data, id);
}

pub fn grew_up(entity: &Entity, was_baby: bool) -> Vec<crate::game::entities::tick::Effect> {
    let mut effects = Vec::new();
    let Some(mob) = state(entity).filter(|mob| was_baby && !mob.baby() && mob.kind.ageable().is_some()) else {
        return effects;
    };
    let keeps_seat = matches!(mob.kind, MobKind::Goat(_)) || super::nether::is_hoglin(entity);
    if entity.vehicle.is_some() && !keeps_seat {
        effects.push(crate::game::entities::tick::Effect::Outgrew);
    }
    if fauna::is_turtle(entity) {
        effects.push(crate::game::entities::tick::Effect::Gift(fauna::TURTLE_GROW_TABLE));
    }
    effects
}

pub fn attack_sound(entity: &mut Entity) -> Option<(Footstep, i32)> {
    rabbit::attack_sound(entity)
        .or_else(|| aquatic::attack_sound(entity))
        .or_else(|| axolotl::attack_sound(entity))
        .or_else(|| fauna::panda_attack_sound(entity))
        .or_else(|| super::hostile::creaking_attack_sound(entity))
}

pub fn on_hit(entity: &mut Entity, (difficulty, world_difficulty): (f32, u8), attack: &MobAttack) -> Hit {
    if let Some(sound) = attack_sound(entity) {
        return Hit { sound: Some(sound), ..Hit::default() };
    }
    let Entity { random, behavior, .. } = entity;
    match &mob_mut(behavior).kind {
        MobKind::Zombie(zombie) => zombie.on_hit(random, difficulty, attack.empty_hand, attack.on_fire),
        MobKind::Hostile(hostile) => Hit { inflicted: hostile.hit_effect(world_difficulty), ..Hit::default() },
        _ => Hit::default(),
    }
}

pub fn ate(entity: &mut Entity) -> crate::game::entities::tick::Effect {
    let eaten = game_event(entity, EAT);
    let Entity { data, behavior, .. } = entity;
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Sheep(sheep) = &mut mob.kind
    {
        sheep::ate(&mut sheep.animal, data);
    }
    eaten
}

pub fn mark_sheared(entity: &mut Entity) {
    hostile::mark_sheared(entity);
    super::golem::mark_sheared(entity);
    if let Behavior::Mob(mob) = &entity.behavior
        && let MobKind::Sheep(_) = mob.kind
    {
        sheep::set_sheared(&mut entity.data, true);
    }
}

pub fn laid(entity: &mut Entity, laid: bool) -> Vec<crate::game::entities::tick::Effect> {
    let placed = laid.then(|| game_event(entity, ENTITY_PLACE));
    let Entity { data, random, behavior, body, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        return Vec::new();
    };
    let MobKind::Chicken(chicken) = &mut mob.kind else {
        return Vec::new();
    };
    let sound = laid.then(|| chicken::egg_sound(data, random, body.position)).flatten();
    chicken.egg_time = chicken::next_egg_time(random);
    sound.into_iter().chain(placed).collect()
}
