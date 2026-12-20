use crate::outbox::Outbox;
use calcite_items::ItemStack;
use calcite_protocol::play::BlockHit;


use super::super::PlayListener;
use super::super::block_item::Used;
use super::super::sight::Signal;
use super::{Held, Swing, UseOrigin, UseResult};
use crate::game::Shared;
use crate::game::entities::projectile::rocket::{attach, new_rocket};
use crate::game::entities::projectile::rocket_tuning;

impl PlayListener {
    pub(in crate::game::play) fn launch_rocket(&mut self, stack: &mut ItemStack, hit: BlockHit, commands: &Outbox, shared: &mut Shared) -> Used {
        if self.entity_data.fall_flying() {
            return Used::Pass;
        }
        let offset = rocket_tuning().placement_offset;
        let step = hit.direction.offset();
        let location = hit.location();
        let position = [0, 1, 2].map(|axis| location[axis] + f64::from(step[axis]) * offset);
        let Some(rocket) = new_rocket(shared.next_entity_id(), position, stack, Some((self.uuid(), self.entity_id))) else {
            return Used::Pass;
        };
        self.spawn_launched(rocket, stack, shared, commands);
        stack.count -= 1;
        Used::Success { to_self: false }
    }

    pub(super) fn boost_with_rocket(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        if !self.entity_data.fall_flying() {
            return UseResult::Pass;
        }
        self.signal(Signal::DropLeashes);
        let Some(mut rocket) = new_rocket(origin.shared.next_entity_id(), self.position(), stack, Some((self.uuid(), self.entity_id))) else {
            return UseResult::Pass;
        };
        attach(&mut rocket, self.entity_id);
        self.spawn_launched(rocket, stack, origin.shared, origin.commands);
        if !self.has_infinite_materials() {
            stack.count -= 1;
        }
        self.award_item_used(stack.item, origin.commands, origin.scores);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }
}
