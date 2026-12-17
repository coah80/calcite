use calcite_data::FluidType;
use std::sync::LazyLock;

use calcite_data::attribute_ids::OXYGEN_BONUS;
use calcite_data::damage_type_ids::DROWN;
use calcite_data::effect_ids::{BREATH_OF_THE_NAUTILUS, CONDUIT_POWER, WATER_BREATHING};
use calcite_items::EquipmentSlot;
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::PlayListener;
use super::combat::{Arena, DamageSource};
use super::effects::EffectInstance;
use super::sight::Signal;
use crate::game::entities::Entities;
use crate::game::entities::mob::dismounts_underwater;
use crate::game::send;

const BUBBLE_COLUMN: &str = "minecraft:bubble_column";
const AIR_REFILL: i32 = 4;
const DROWNED_AIR: i32 = -20;
const DROWN_EVENT: u8 = 67;
const DROWN_DAMAGE: f32 = 2.0;
const TURTLE_HELMET_BREATH: i32 = 200;

static TURTLE_HELMET: LazyLock<u32> = LazyLock::new(|| {
    calcite_data::registry("minecraft:item").and_then(|items| items.id_of("minecraft:turtle_helmet")).expect("vanilla has the turtle helmet") as u32
});

impl PlayListener {
    pub(super) fn tick_turtle_helmet(&mut self, arena: &mut Arena) {
        if self.movement.wetness.contact.eyes_in(FluidType::is_water) || !self.wears(*TURTLE_HELMET) {
            return;
        }
        let mut breath = EffectInstance::new(WATER_BREATHING, TURTLE_HELMET_BREATH, 0, false, false);
        breath.show_icon = true;
        self.add_effect(breath, arena);
    }

    fn wears(&self, item: u32) -> bool {
        EquipmentSlot::VALUES.into_iter().any(|slot| {
            self.equipped(slot).is_some_and(|stack| stack.item == item && stack.equippable().is_some_and(|equippable| equippable.slot == slot))
        })
    }

    pub(super) fn breathe(&mut self, arena: &mut Arena, entities: &mut Entities) {
        if !self.eyes_under_water(arena) {
            self.refill_air();
            return;
        }
        let water_breathing = [WATER_BREATHING, CONDUIT_POWER, BREATH_OF_THE_NAUTILUS].into_iter().any(|effect| self.effects.has(effect));
        if !water_breathing && !self.abilities.invulnerable() {
            let air = self.decreased_air();
            self.entity_data.set_air(air);
            if air <= DROWNED_AIR {
                self.drown(arena);
            }
        } else if self.effects_refill_air() {
            self.refill_air();
        }
        self.dismount_underwater(arena, entities);
    }

    fn eyes_under_water(&self, arena: &Arena) -> bool {
        if !self.movement.wetness.contact.eyes_in(FluidType::is_water) {
            return false;
        }
        let eye = self.eye_position(arena.shared, true).map(|axis| axis.floor() as i32);
        arena.shared.world.block_state(self.level, eye).block().name() != BUBBLE_COLUMN
    }

    fn effects_refill_air(&self) -> bool {
        !self.effects.has(BREATH_OF_THE_NAUTILUS) || self.effects.has(WATER_BREATHING) || self.effects.has(CONDUIT_POWER)
    }

    fn refill_air(&mut self) {
        let air = self.entity_data.air();
        if air < self.max_air {
            self.entity_data.set_air(air.saturating_add(AIR_REFILL).min(self.max_air));
        }
    }

    fn decreased_air(&mut self) -> i32 {
        let air = self.entity_data.air();
        self.attributes.ensure(OXYGEN_BONUS);
        let bonus = self.attributes.value(OXYGEN_BONUS);
        if bonus > 0.0 && self.random.next_double() >= 1.0 / (bonus + 1.0) { air } else { air - 1 }
    }

    fn drown(&mut self, arena: &mut Arena) {
        self.entity_data.set_air(0);
        let packet = play::entity_event(self.entity_id, DROWN_EVENT);
        send(arena.commands, packet.clone());
        self.signal(Signal::ToTrackers(packet));
        self.hurt(&DamageSource::of(DROWN.get()), DROWN_DAMAGE, arena);
    }

    fn dismount_underwater(&mut self, arena: &mut Arena, entities: &mut Entities) {
        let dismounts = self
            .vehicle
            .and_then(|vehicle| entities.get(vehicle))
            .is_some_and(|carrier| dismounts_underwater(carrier.kind));
        if dismounts {
            self.leave_vehicle_in_tick(entities, arena.shared, arena.commands);
        }
    }
}
