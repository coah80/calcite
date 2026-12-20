use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::fauna::{feed_pet, is_tame, set_pet_owner, set_tame_flag, taming_event};
use super::super::interact::{Interacted, Interactor, Swing, equip_on_target};
use super::super::living::can_heal_naturally;
use super::super::voice::Voice;
use super::super::{mob_mut, state};
use super::{eats, used_food};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

const TAMING_ODDS: i32 = 3;
const HEALING_FACTOR: f32 = 2.0;
const DEFAULT_HEAL: f32 = 1.0;

fn done(swing: Swing, held: super::super::interact::Held, effects: Vec<Effect>) -> Option<Interacted> {
    Some(Interacted { swing: Some(swing), held, effects })
}

fn eating_sound(entity: &mut Entity) -> Option<Effect> {
    let position = entity.body.position;
    let Entity { data, random, behavior, .. } = entity;
    mob_mut(behavior).make_sound(data, random, (position, false), Voice::Eat)
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if state(entity)?.baby() {
        return None;
    }
    let tame = is_tame(&entity.data);
    if tame && player.secondary {
        return done(Swing::Predicted, super::super::interact::Held::Kept, vec![Effect::OpenMount(player.uuid)]);
    }
    let food = eats(entity, player.held);
    if !player.held.is_empty() {
        if !tame && food {
            let held = used_food(player.held);
            let effects = try_to_tame(entity, player);
            return done(Swing::Server, held, effects);
        }
        if food && can_heal_naturally(&entity.data, &state(entity)?.living) {
            let held = used_food(player.held);
            feed_pet(entity, player.held, HEALING_FACTOR, DEFAULT_HEAL);
            return done(Swing::Predicted, held, eating_sound(entity).into_iter().collect());
        }
        let equipped = equip_on_target(entity, player.held);
        if equipped.swing.is_some() {
            return Some(equipped);
        }
    }
    if tame && !player.secondary && !food {
        return done(Swing::Predicted, super::super::interact::Held::Kept, vec![Effect::Ride(player.uuid)]);
    }
    None
}

fn apply_taming(entity: &mut Entity, owner: u128) {
    set_tame_flag(&mut entity.data, true);
    set_pet_owner(&mut entity.data, Some(owner));
    mob_mut(&mut entity.behavior).navigation.path.stop();
}

fn try_to_tame(entity: &mut Entity, player: &Interactor) -> Vec<Effect> {
    let tamed = entity.random.next_int_bounded(TAMING_ODDS) == 0;
    let mut effects = Vec::new();
    if tamed && player.tame_event {
        effects.push(Effect::tame(player.uuid, apply_taming));
        effects.extend(eating_sound(entity));
        return effects;
    }
    if tamed {
        apply_taming(entity, player.uuid);
        effects.push(Effect::Tamed(player.uuid));
    }
    effects.push(Effect::ToTrackers(play::entity_event(entity.id, taming_event(tamed))));
    effects.extend(eating_sound(entity));
    effects
}
