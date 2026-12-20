use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::ageable::in_item_tag;
use super::super::interact::{Held, Interacted, Interactor, Swing, animal_interact, dye_use};
use super::super::living::can_heal_naturally;
use super::super::{MobKind, mob_mut, state};
use super::care::{dye_of, feed, owned_by};
use super::pet::{self, set_owner};
use super::{Fauna, cat, ocelot};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;

const COLLAR_DYES: &str = "minecraft:cat_collar_dyes";
const TAMING_ODDS: i32 = 3;
const HEALING_FACTOR: f32 = 1.0;
const DEFAULT_HEAL: f32 = 1.0;
const EAT_VOLUME: f32 = 1.0;
const EAT_PITCH: f32 = 1.0;
const TRUST_PARTICLES: usize = 7;

fn success(held: Held, effects: Vec<Effect>) -> Interacted {
    Interacted { swing: Some(Swing::Predicted), held, effects }
}

fn require_persistence(entity: &mut Entity) {
    mob_mut(&mut entity.behavior).persistence_required = true;
}

fn eating_sound(entity: &Entity) -> Option<Effect> {
    if entity.data.boolean(SILENT) {
        return None;
    }
    let baby = state(entity).is_some_and(|mob| mob.baby());
    let sound = cat::eat_sound(&entity.data, baby)?;
    Some(Effect::Sound(Footstep { sound: sound.into(), volume: EAT_VOLUME, pitch: EAT_PITCH, position: entity.body.position }, NEUTRAL))
}

fn with_eating_sound(entity: &Entity, mut interacted: Interacted) -> Interacted {
    if interacted.swing.is_some() {
        interacted.effects.extend(eating_sound(entity));
    }
    interacted
}

pub fn cat_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let held = player.held;
    let food = !held.is_empty() && cat::is_food(held.item);
    if pet::is_tame(&entity.data) && owned_by(entity, player) {
        return owner_interact(entity, player);
    }
    if !pet::is_tame(&entity.data) && food {
        let mut effects = try_to_tame(entity, player);
        require_persistence(entity);
        effects.extend(eating_sound(entity));
        return success(Held::Used, effects);
    }
    let fed = animal_interact(entity, player);
    let interacted = with_eating_sound(entity, fed);
    if interacted.swing.is_some() {
        require_persistence(entity);
    }
    interacted
}

fn owner_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let held = player.held;
    if !held.is_empty() && in_item_tag(held.item, COLLAR_DYES) {
        if let Some(color) = dye_of(held).filter(|&color| color != cat::collar_color(&entity.data)) {
            let sound = dye_use(entity, None);
            cat::set_collar_color(&mut entity.data, color);
            require_persistence(entity);
            return success(Held::Consumed, vec![sound]);
        }
    } else if !held.is_empty() && cat::is_food(held.item) && state(entity).is_some_and(|mob| can_heal_naturally(&entity.data, &mob.living)) {
        feed(entity, held, HEALING_FACTOR, DEFAULT_HEAL);
        return success(Held::Used, eating_sound(entity).into_iter().collect());
    }
    let fed = animal_interact(entity, player);
    let parent = with_eating_sound(entity, fed);
    if parent.swing.is_some() {
        return parent;
    }
    if let MobKind::Fauna(Fauna::Cat(cat)) = &mut mob_mut(&mut entity.behavior).kind {
        cat.pet.ordered_to_sit = !cat.pet.ordered_to_sit;
    }
    Interacted { swing: Some(Swing::Predicted), held: Held::Free, effects: parent.effects }
}

fn apply_taming(entity: &mut Entity, owner: u128) {
    cat::set_tame(entity, true);
    set_owner(&mut entity.data, Some(owner));
    if let MobKind::Fauna(Fauna::Cat(cat)) = &mut mob_mut(&mut entity.behavior).kind {
        cat.pet.ordered_to_sit = true;
    }
}

fn try_to_tame(entity: &mut Entity, player: &Interactor) -> Vec<Effect> {
    let tamed = entity.random.next_int_bounded(TAMING_ODDS) == 0;
    let mut effects = Vec::new();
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

fn tempting(entity: &Entity) -> bool {
    matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Fauna(Fauna::Ocelot(ocelot))) if ocelot.feline.tempting)
}

fn within_feeding_reach(entity: &Entity, player: &Interactor) -> bool {
    let [dx, dy, dz] = std::array::from_fn(|axis| player.position[axis] - entity.body.position[axis]);
    dx * dx + dy * dy + dz * dz < ocelot::FEED_RANGE_SQR
}

pub fn ocelot_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let held = player.held;
    let wins_trust = tempting(entity) && !ocelot::trusting(&entity.data) && !held.is_empty() && ocelot::is_food(held.item) && within_feeding_reach(entity, player);
    if !wins_trust {
        return animal_interact(entity, player);
    }
    let trusts = entity.random.next_int_bounded(ocelot::TRUST_ODDS) == 0;
    if trusts {
        ocelot::trust(entity);
    }
    for _ in 0..TRUST_PARTICLES {
        for _ in 0..3 {
            entity.random.next_gaussian();
        }
        for _ in 0..3 {
            entity.random.next_double();
        }
    }
    let event = if trusts { ocelot::TRUST_EVENT } else { ocelot::DISTRUST_EVENT };
    success(Held::Used, vec![Effect::ToTrackers(play::entity_event(entity.id, event))])
}
