use crate::outbox::Outbox;
use calcite_items::ItemStack;
use calcite_physics::SupportType;
use calcite_protocol::play::BlockHit;
use calcite_worldgen::feature::LevelReader;


use super::PlayListener;
use super::block_item::Used;
use super::vibrations::ITEM_INTERACT_FINISH;
use crate::game::Shared;

impl PlayListener {
    pub(super) fn use_bone_meal(&mut self, stack: &mut ItemStack, hit: BlockHit, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        level.plugin_events.bonemeal = Some(Some(self.uuid()));
        let result = level.fertilize(hit.pos);
        level.plugin_events.bonemeal = None;
        let grew = match result {
            Ok(grew) => grew,
            Err(_) => return Used::Fail,
        };
        let watered = !grew && level.face_sturdy(level.block(hit.pos), hit.pos, hit.direction, SupportType::Full) && level.fertilize_water(hit.direction.relative(hit.pos), Some(hit.direction));
        if !grew && !watered {
            return Used::Pass;
        }
        stack.count -= 1;
        if !stack.is_empty() && stack.interact_vibrations() {
            self.vibrate(ITEM_INTERACT_FINISH);
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        Used::Success { to_self: grew }
    }
}
