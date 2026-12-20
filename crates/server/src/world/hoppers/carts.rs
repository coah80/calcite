use calcite_items::ItemStack;

use super::super::Level;
use super::inventory::{Inventory, Kind};

const ABOVE: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CartPull {
    Taken,
    Refused,
    NoContainer,
}

impl Level {
    pub(crate) fn cart_move(&mut self, cart: i32, [x, y, z]: [f64; 3]) -> Option<super::Move> {
        let center = [x, y + ABOVE, z];
        let above = center.map(|axis| axis.floor() as i32);
        Some(super::Move::pull(self.container_at(above, center)?, cart_inventory(cart, above)))
    }

    pub fn hopper_cart_pull(&mut self, cart: i32, position: [f64; 3]) -> CartPull {
        let Some(movement) = self.cart_move(cart, position) else { return CartPull::NoContainer };
        if self.pull_from(movement.source, movement.destination) { CartPull::Taken } else { CartPull::Refused }
    }

    pub fn insert_into_entity_chest(&mut self, id: i32, stack: ItemStack) -> Option<ItemStack> {
        let mut own = cart_inventory(id, [0; 3]);
        self.add_item(None, &mut own, stack, None)
    }
}

fn cart_inventory(id: i32, first: [i32; 3]) -> Inventory {
    Inventory { first, second: None, kind: Kind::Entity(id) }
}
