use calcite_random::RandomSource;

use super::super::ageable::in_item_tag;
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is};
use super::super::monster::HOSTILE;
use super::super::{MobKind, mob_mut};
use super::creeper::{self, Creeper};
use super::Hostile;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::{Effect, Heard};
use crate::game::entities::game_event;
use crate::game::entities::lingering::EffectCloud;
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;
use crate::world::explosion::Calculator;

const PRIMED_SOUND: &str = "minecraft:entity.creeper.primed";
const PRIMED_VOLUME: f32 = 1.0;
const PRIMED_PITCH: f32 = 0.5;
const PRIME_FUSE: &str = "minecraft:prime_fuse";
const IGNITERS: &str = "minecraft:creeper_igniters";
const FIRE_CHARGE: &str = "minecraft:fire_charge";
const FIRE_CHARGE_SOUND: &str = "minecraft:item.firecharge.use";
const FLINT_AND_STEEL_SOUND: &str = "minecraft:item.flintandsteel.use";
const IGNITE_PITCH_SPREAD: f32 = 0.4;
const IGNITE_PITCH_BASE: f32 = 0.8;

fn creeper_mut(entity: &mut Entity) -> Option<&mut Creeper> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Hostile(Hostile::Creeper(creeper)) => Some(creeper),
            _ => None,
        },
        _ => None,
    }
}

pub fn tick_swell(entity: &mut Entity, effects: &mut Vec<Effect>) -> bool {
    if !super::super::tick::alive(entity) {
        return false;
    }
    let Entity { data, behavior, .. } = &mut *entity;
    let Behavior::Mob(mob) = behavior else {
        return false;
    };
    let MobKind::Hostile(Hostile::Creeper(creeper)) = &mut mob.kind else {
        return false;
    };
    let swelled = creeper.swell(data);
    if swelled.primed {
        if !entity.data.boolean(SILENT) {
            let position = entity.body.position;
            effects.push(Effect::Sound(Footstep { sound: sound_id(PRIMED_SOUND).into(), volume: PRIMED_VOLUME, pitch: PRIMED_PITCH, position }, HOSTILE));
        }
        effects.push(game_event(entity, PRIME_FUSE));
    }
    let Some(radius) = swelled.explosion else {
        return false;
    };
    explode(entity, radius, effects);
    true
}

fn explode(entity: &mut Entity, radius: f32, effects: &mut Vec<Effect>) {
    mob_mut(&mut entity.behavior).combat.dead = true;
    effects.push(Effect::Explode(Box::new(Explosion {
        center: entity.body.position,
        radius,
        fire: entity.incendiary.unwrap_or(false),
        interaction: Interaction::Mob,
        calculator: Calculator::Default,
        source: Some(Source::of(entity)),
        owner: Some(entity.uuid),
        silent: entity.data.boolean(SILENT),
        damage: None,
        wind: None,
        shaped: None,
    })));
    let lingering: Vec<_> = mob_mut(&mut entity.behavior).living.effects.iter().cloned().collect();
    if !lingering.is_empty() {
        effects.push(Effect::Cloud(Box::new(EffectCloud { position: entity.body.position, effects: lingering })));
    }
    effects.push(Effect::Die);
}

pub fn drops_skulls(entity: &Entity) -> bool {
    match &entity.behavior {
        Behavior::Mob(mob) => matches!(&mob.kind, MobKind::Hostile(Hostile::Creeper(creeper)) if creeper.drops_skulls(&entity.data)),
        _ => false,
    }
}

pub fn dropped_skulls(entity: &mut Entity) {
    if let Some(creeper) = creeper_mut(entity) {
        creeper.dropped_skulls = true;
    }
}

pub fn fell(entity: &mut Entity, fall_distance: f64) {
    if let Some(creeper) = creeper_mut(entity) {
        creeper.fell(fall_distance);
    }
}

pub fn charge(entity: &mut Entity) {
    if creeper_mut(entity).is_some() {
        creeper::power(&mut entity.data);
    }
}

pub fn ignite_with(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    creeper_mut(entity)?;
    if !in_item_tag(player.held.item, IGNITERS) {
        return None;
    }
    let sound = if held_is(player.held, FIRE_CHARGE) { FIRE_CHARGE_SOUND } else { FLINT_AND_STEEL_SOUND };
    let pitch = entity.random.next_float() * IGNITE_PITCH_SPREAD + IGNITE_PITCH_BASE;
    let source = mob_mut(&mut entity.behavior).sound_source();
    let footstep = Footstep { sound: sound_id(sound).into(), volume: 1.0, pitch, position: entity.body.position };
    creeper::ignite(&mut entity.data);
    let held = if player.held.is_damageable() { Held::Worn } else { Held::Consumed };
    Some(Interacted {
        swing: Some(Swing::Predicted),
        held,
        effects: vec![Effect::Heard(Heard { sound: footstep, source, entity: false, except: Some(player.uuid) })],
    })
}
