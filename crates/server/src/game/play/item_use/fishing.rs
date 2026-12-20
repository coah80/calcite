use calcite_data::entity_type_id;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::vibrations::{ITEM_INTERACT_FINISH, ITEM_INTERACT_START};
use super::{Held, Swing, UseContext, UseOrigin, UseResult};
use crate::game::play::wear::Wear;
use crate::game::entities::fishing::{Caster, cast};
use crate::game::entities::create_entity;
use crate::game::play::chatting::Followup;
use super::sounds::registered;

const BOBBER: &str = "minecraft:fishing_bobber";
const THROW_SOUND: &str = "minecraft:entity.fishing_bobber.throw";
const THROW_VOLUME: f32 = 0.5;
const RETRIEVE_SOUND: &str = "minecraft:entity.fishing_bobber.retrieve";
const PITCH: f32 = 0.4;
const PITCH_SPREAD: f32 = 0.4;
const PITCH_BASE: f32 = 0.8;
const NEUTRAL: i32 = 6;
const TICKS_PER_SECOND: f32 = 20.0;

pub fn retrieve_pitch(roll: f32) -> f32 {
    PITCH / (roll * PITCH_SPREAD + PITCH_BASE)
}

impl PlayListener {
    pub(super) fn use_fishing_rod(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        if let Some(hook) = self.fishing {
            origin.followups.push(Followup::Reel { hook, slot });
            return UseResult::Success { swing: Swing::Predicted, held: Held::Same };
        }
        let roll = origin.shared.world.levels[self.level].random.next_float();
        self.sound_for_all(registered(THROW_SOUND), NEUTRAL, THROW_VOLUME, retrieve_pitch(roll), &mut origin.context());
        let lure = self.wielder_value(stack, "minecraft:fishing_time_reduction", origin.shared, 0.0).max(0.0);
        let luck = (self.wielder_value(stack, "minecraft:fishing_luck_bonus", origin.shared, 0.0) as i32).max(0);
        let kind = entity_type_id(BOBBER).expect("vanilla has fishing bobbers");
        let Some(mut entity) = create_entity(kind, origin.shared.next_entity_id()) else {
            return UseResult::Pass;
        };
        let [x, y, z] = self.movement.body.position;
        let caster = Caster {
            uuid: self.uuid(),
            entity_id: self.entity_id,
            position: [x, y, z],
            eye_y: y + self.eye_height(origin.shared),
            rotation: self.movement.body.rotation,
        };
        cast(&mut entity, &caster, luck, (lure * TICKS_PER_SECOND) as i32);
        self.fishing = Some(entity.id);
        self.spawn_launched(entity, stack, origin.shared, origin.commands);
        self.award_item_used(stack.item, origin.commands, origin.scores);
        if stack.interact_vibrations() {
            self.vibrate(ITEM_INTERACT_START);
        }
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }
}

pub struct Reel {
    pub pitch_roll: f32,
    pub fishes: i32,
    pub damage: i32,
    pub slot: EquipmentSlot,
}

impl PlayListener {
    pub(in crate::game) fn finish_reel(&mut self, reel: &Reel, context: &mut UseContext) {
        self.fishing = None;
        for _ in 0..reel.fishes {
            self.award_named_stat("minecraft:custom", "minecraft:fish_caught", 1, context.commands, context.scores);
        }
        let before = self.inventory.item_by_slot(reel.slot).cloned();
        self.hurt_equipped(reel.slot, reel.damage.max(0), &mut Wear { shared: context.shared, commands: context.commands, scores: context.scores });
        let changed = self.inventory.item_by_slot(reel.slot).cloned() != before;
        self.sound_for_all(registered(RETRIEVE_SOUND), NEUTRAL, 1.0, retrieve_pitch(reel.pitch_roll), context);
        if self.inventory.item_by_slot(reel.slot).is_some_and(|rod| !rod.is_empty() && rod.interact_vibrations()) {
            self.vibrate(ITEM_INTERACT_FINISH);
        }
        if changed {
            self.send_all_inventory_data(context.commands, context.shared);
        }
    }
}
