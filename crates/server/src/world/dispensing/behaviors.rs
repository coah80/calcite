use calcite_items::ItemStack;

use super::super::Level;
use super::{Outcome, Source};

impl Level {
    pub fn drop_dispensed(&mut self, source: Source, stack: &mut ItemStack, velocity: Option<[f64; 3]>) -> Outcome {
        let thrown = stack.split(1);
        if let Some(delta) = velocity {
            let mut position = source.toward_facing(super::REACH);
            position[1] -= if source.facing.is_horizontal() { super::HORIZONTAL_DROP } else { super::VERTICAL_DROP };
            self.throw_item(position, delta, thrown);
        } else { self.spawn_item(source.pos, source.facing, thrown); }
        Outcome::Success
    }

    pub fn insert_dispensed(&mut self, source: Source, stack: &mut ItemStack) -> Outcome {
        let own = self.inventory_at(source.pos);
        let Some(mut into) = self.container_at_block(source.target()) else {
            return Outcome::Failure;
        };
        let remaining = self.add_item(own, &mut into, stack.copy_with_count(1), Some(source.facing.opposite()));
        if remaining.is_some_and(|remaining| !remaining.is_empty()) {
            return Outcome::Stopped;
        }
        stack.count -= 1;
        Outcome::Success
    }
}
