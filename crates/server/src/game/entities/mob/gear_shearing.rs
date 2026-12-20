use calcite_items::{EquipmentSlot, ItemStack};

use super::fauna::{Fauna, owned_by_player};
use super::interact::{Held, Interacted, Interactor, Swing, held_is, sheared_by, wear_held};
use super::wearing::set_item_slot;
use super::{MobKind, MobState};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::HeldStep;
use crate::game::play::{HeldSound, held_equip_sound};

const SHEARS: &str = "minecraft:shears";
const PREVENT_ARMOR_CHANGE: &str = "minecraft:prevent_armor_change";
const VOLUME: f32 = 1.0;
const PITCH: f32 = 1.0;

struct Shearable {
    slot: EquipmentSlot,
    stack: ItemStack,
    sound: Option<HeldSound>,
}

pub fn can_shear(entity: &Entity, player: &Interactor) -> bool {
    if !held_is(player.held, SHEARS) { return false; }
    let Some(mob) = super::state(entity) else { return false };
    if !player.secondary && can_shear_equipment(entity, mob, player) && shearable(mob, player.creative).is_some() { return true; }
    match &mob.kind {
        MobKind::Sheep(_) => !mob.baby() && !super::sheep::sheared(&entity.data),
        MobKind::Mooshroom(_) => !mob.baby(),
        MobKind::Golem(_) => super::golem::ready_for_shearing(entity) || super::golem::copper_shearable(entity),
        MobKind::Hostile(_) => super::hostile::can_shear(entity),
        _ => false,
    }
}

pub fn shear_equipment(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !held_is(player.held, SHEARS) || player.secondary {
        return None;
    }
    let mob = super::state(entity)?;
    if !can_shear_equipment(entity, mob, player) {
        return None;
    }
    let Shearable { slot, stack, sound } = shearable(mob, player.creative)?;
    let source = mob.sound_source();
    let drop_at = drop_position(entity);
    let mut effects = vec![wear_held(player)];
    set_item_slot(entity, slot, None, &mut effects);
    effects.push(sheared_by(entity, player));
    effects.push(Effect::DropAt(stack.clone(), drop_at));
    effects.push(Effect::ShearedEquipment(player.uuid, Box::new(stack)));
    if let Some(sound) = sound.filter(|_| !entity.data.boolean(SILENT)) {
        effects.push(HeldStep { sound, volume: VOLUME, pitch: PITCH, position: entity.body.position }.effect(source));
    }
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects })
}

fn can_shear_equipment(entity: &Entity, mob: &MobState, player: &Interactor) -> bool {
    match &mob.kind {
        MobKind::Fauna(Fauna::Wolf(_)) => owned_by_player(entity, player),
        _ => entity.passengers.is_empty(),
    }
}

fn shearable(mob: &MobState, creative: bool) -> Option<Shearable> {
    EquipmentSlot::VALUES.into_iter().find_map(|slot| {
        let stack = mob.equipment.get(slot)?;
        let equippable = stack.equippable().filter(|equippable| equippable.can_be_sheared && equippable.slot == slot)?;
        let sound = equippable.shearing_sound.map(held_equip_sound);
        (creative || !stack.has_enchantment_effect(PREVENT_ARMOR_CHANGE)).then(|| Shearable { slot, stack: stack.clone(), sound })
    })
}

pub(super) fn drop_position(entity: &Entity) -> [f64; 3] {
    let offset = super::seats::drop_offset(entity);
    [0, 1, 2].map(|axis| entity.body.position[axis] + offset[axis])
}
