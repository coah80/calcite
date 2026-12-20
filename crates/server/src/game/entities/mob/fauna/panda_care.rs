use calcite_ai::{PANDA_ON_BACK, PANDA_SITTING};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_protocol::play;

use super::super::ageable::{Ageable, feeding_seconds};
use super::super::interact::{Held, Interacted, Interactor, Swing, animal_interact};
use super::super::wearing::set_item_slot;
use super::super::{MobKind, mob_mut, state};
use super::Fauna;
use super::panda;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;


const LOVE_EVENT: u8 = 18;
const GOLDEN_DANDELION: &str = "minecraft:golden_dandelion";

fn fed(effects: Vec<Effect>) -> Interacted {
    Interacted { swing: Some(Swing::Server), held: Held::Used, effects }
}

pub fn panda_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    if panda::scared(&entity.data, player.thundering) {
        return Interacted::pass();
    }
    if panda::has(&entity.data, PANDA_ON_BACK) {
        panda::set_flag(&mut entity.data, PANDA_ON_BACK, false);
        return Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() };
    }
    let held = player.held;
    let baby = state(entity).is_some_and(|mob| mob.baby());
    if held.is_empty() || !panda::is_food(held.item) {
        if baby && player.is_holding(GOLDEN_DANDELION) {
            return animal_interact(entity, player);
        }
        return Interacted::pass();
    }
    let mob = mob_mut(&mut entity.behavior);
    if player.targeting && let MobKind::Fauna(Fauna::Panda(panda)) = &mut mob.kind {
        panda.mind.got_bamboo = true;
    }
    let Some(animal) = mob.kind.animal_mut() else {
        return Interacted::pass();
    };
    let age = animal.ageable.age;
    if baby && !Ageable::age_locked(&entity.data) {
        let seconds = feeding_seconds(-age);
        animal.ageable.age_up(&mut entity.data, seconds, true);
        let effects = super::super::grew_up(entity, true).into_iter().collect();
        return fed(effects);
    }
    if baby {
        return Interacted::pass();
    }
    if age == 0 && animal.in_love <= 0 {
        player.fall_in_love(animal);
        return fed(vec![Effect::ToTrackers(play::entity_event(entity.id, LOVE_EVENT))]);
    }
    if panda::has(&entity.data, PANDA_SITTING) || entity.in_water() {
        return Interacted::pass();
    }
    let mob = mob_mut(&mut entity.behavior);
    mob.living.zza = 0.0;
    mob.navigation.path.stop();
    panda::set_flag(&mut entity.data, PANDA_SITTING, true);
    panda::set_eating(&mut entity.data, true);
    let mut effects = Vec::new();
    let current = state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand)).filter(|stack| !stack.is_empty()).cloned();
    if let Some(current) = current.filter(|_| !player.infinite) {
        effects.push(Effect::Drop(current));
    }
    set_item_slot(entity, EquipmentSlot::MainHand, Some(ItemStack::new(held.item, 1, Patch::default())), &mut effects);
    fed(effects)
}
