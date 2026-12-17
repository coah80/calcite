use super::entity::{Behavior, Entity};
use crate::game::play::{DirtyData, Live};
use crate::game::tracking::Subject;
use calcite_java::mth::pack_degrees;
use calcite_protocol::play::CartStep;

impl Subject for Entity {
    fn position(&self) -> [f64; 3] {
        self.body.position
    }

    fn take_cart_steps(&mut self) -> Option<Vec<CartStep>> {
        let cart = super::minecart::state_mut(self)?;
        let steps = std::mem::take(&mut cart.lerp_steps);
        Some(steps.into_iter().map(|step| CartStep { position: step.position, movement: step.movement, rotation: [pack_degrees(step.y_rot), pack_degrees(step.x_rot)], weight: step.weight }).collect())
    }

    fn take_sync_velocity(&mut self) -> bool {
        std::mem::take(&mut self.sync_velocity)
    }

    fn take_sync_position(&mut self) -> bool {
        std::mem::take(&mut self.body.sync_position)
    }

    fn live(&self) -> Live {
        Entity::live(self)
    }

    fn update_data_before_sync(&mut self) {
        if matches!(self.behavior, Behavior::Mob(_)) {
            super::mob::update_dirty_effects(self);
        }
    }

    fn data_dirty(&self) -> bool {
        self.data.is_dirty()
    }

    fn take_dirty_data(&mut self) -> Option<DirtyData> {
        let packet = self.data.pack_dirty(self.id)?;
        Some(DirtyData {
            packet,
            pairing: self.data.pairing(self.id),
        })
    }

    fn take_dirty_attributes(&mut self) -> Option<crate::game::tracking::DirtyAttributes> {
        let Behavior::Mob(mob) = &mut self.behavior else { return None; };
        mob.living.attributes.take_dirty(self.id, None)
    }

    fn clear_needs_sync(&mut self) {
        self.body.needs_sync = false;
    }

    fn pairing_extras(&self) -> Vec<Vec<u8>> {
        match &self.behavior {
            Behavior::Mob(mob) => mob.living.attributes.syncable(self.id).into_iter().chain(mob.equipment.pairing(self.id)).collect(),
            _ => Vec::new(),
        }
    }

    fn collisions(&self) -> Option<[bool; 2]> {
        match self.behavior {
            Behavior::Item(_) => Some(self.body.collisions()),
            Behavior::Orb(_) | Behavior::Falling(_) | Behavior::Tnt(_) | Behavior::Mob(_) | Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Cloud(_) | Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Knot(_) | Behavior::Crystal | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Eye(_) | Behavior::Cushion(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_) => None,
        }
    }

    fn requires_precise_position(&self) -> bool {
        match &self.behavior {
            Behavior::Falling(falling) => falling.requires_precise_position(),
            Behavior::Tnt(tnt) => tnt.requires_precise_position(),
            Behavior::Mob(_) => super::mob::happy_ghast_precise(self),
            Behavior::Item(_) | Behavior::Orb(_) |Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Cloud(_) | Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Knot(_) | Behavior::Crystal | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Eye(_) | Behavior::Cushion(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_) => false,
        }
    }

    fn spawn_position(&self) -> Option<[f64; 3]> {
        super::knot_pos(self).or_else(|| super::hanging::hanging(self).map(|hanging| hanging.pos)).map(|pos| pos.map(f64::from))
    }

    fn add_entity_data(&self) -> i32 {
        match &self.behavior {
            Behavior::Falling(falling) => i32::from(falling.state.id()),
            Behavior::Projectile(_) | Behavior::Arrow(_) => 0,
            Behavior::Hook(hook) => hook.owner_id,
            Behavior::Mob(_) => i32::from(super::mob::warden_emerging(self)),
            Behavior::Item(_) | Behavior::Orb(_) | Behavior::Tnt(_) | Behavior::Cloud(_) | Behavior::Lightning(_) | Behavior::Knot(_) | Behavior::Crystal | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Eye(_) | Behavior::Cushion(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_) => 0,
            Behavior::Frame(frame) => frame.hanging.direction as i32,
            Behavior::Painting(painting) => painting.hanging.direction as i32,
        }
    }
}
