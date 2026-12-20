use calcite_data::effect_ids::POISON;
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::interact::{Held, Interacted, Interactor, Swing, animal_interact};
use super::super::{MobKind, add_effect, mob_mut};
use super::care::owned_by;
use super::pet::{self, set_owner, set_tame_flag};
use super::{Fauna, parrot};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::EffectInstance;
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;

const TAMING_ODDS: i32 = 10;
const EAT_VOLUME: f32 = 1.0;
const POISON_TICKS: i32 = 900;

fn success(held: Held, effects: Vec<Effect>) -> Interacted {
    Interacted { swing: Some(Swing::Predicted), held, effects }
}

pub fn parrot_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let held = player.held;
    if !held.is_empty() && parrot::is_poisonous(held.item) {
        return poison(entity, player);
    }
    let tame = pet::is_tame(&entity.data);
    if !tame && !held.is_empty() && parrot::is_food(held.item) {
        return success(Held::Used, try_to_tame(entity, player));
    }
    if !entity.body.on_ground || !tame || !owned_by(entity, player) {
        return animal_interact(entity, player);
    }
    if let MobKind::Fauna(Fauna::Parrot(parrot)) = &mut mob_mut(&mut entity.behavior).kind {
        parrot.pet.ordered_to_sit = !parrot.pet.ordered_to_sit;
    }
    success(Held::Free, Vec::new())
}

fn apply_taming(entity: &mut Entity, owner: u128) {
    set_tame_flag(&mut entity.data, true);
    set_owner(&mut entity.data, Some(owner));
}

fn try_to_tame(entity: &mut Entity, player: &Interactor) -> Vec<Effect> {
    let mut effects = Vec::new();
    if !entity.data.boolean(SILENT) {
        let pitch = parrot::pitch(&mut entity.random);
        let sound = parrot::voice(super::super::voice::Voice::Eat).expect("parrots have an eating sound");
        effects.push(Effect::Sound(Footstep { sound: sound.into(), volume: EAT_VOLUME, pitch, position: entity.body.position }, NEUTRAL));
    }
    let tamed = entity.random.next_int_bounded(TAMING_ODDS) == 0;
    if tamed && player.tame_event {
        effects.push(Effect::tame(player.uuid, apply_taming));
        return effects;
    }
    if tamed {
        apply_taming(entity, player.uuid);
        effects.push(Effect::Tamed(player.uuid));
    }
    effects.push(Effect::ToTrackers(play::entity_event(entity.id, pet::taming_event(tamed))));
    effects
}

fn poison(entity: &mut Entity, player: &Interactor) -> Interacted {
    let mut effects = Vec::new();
    add_effect(entity, EffectInstance::new(POISON, POISON_TICKS, 0, false, true), &mut effects);
    if player.infinite || !entity.invulnerable {
        effects.push(Effect::PlayerAttack(player.uuid, f32::MAX));
    }
    success(Held::Used, effects)
}
