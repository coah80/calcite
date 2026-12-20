use calcite_data::entity_type_id;
use calcite_items::ItemStack;
use calcite_java::mth;
use calcite_random::RandomSource;

use super::item::{LIFETIME, NEVER_PICK_UP};
use super::{Behavior, Entity, ITEM_ENTITY, create_entity};
use crate::game::play::PlayListener;
use crate::game::{Game, Listener, Shared};
use crate::messages::ConnectionId;
use crate::game::block_drops::{PICKUP_DELAY, item_entity};

const LIGHTNING_DROP_INVULNERABLE_TICKS: i32 = 20;
const HAND_OFFSET: f32 = 0.3;
const THROW_POWER: f32 = 0.3;
const SPREAD: f32 = 0.02;
const UPWARD: f32 = 0.1;
const DROP_PICKUP_DELAY: i32 = 40;

pub enum Dropped {
    Fake,
    Owned,
    Thrown { delta: [f64; 3], from_hand: bool },
}

pub fn throw_movement(player: &mut PlayListener) -> [f64; 3] {
    let [y_rot, x_rot] = player.rotation();
    let radians = |degrees: f32| f64::from(degrees * mth::DEG_TO_RAD);
    let (sin_x, cos_x) = (mth::sin(radians(x_rot)), mth::cos(radians(x_rot)));
    let (sin_y, cos_y) = (mth::sin(radians(y_rot)), mth::cos(radians(y_rot)));
    let random = player.random();
    let direction = random.next_float() * (std::f32::consts::PI * 2.0);
    let spread = SPREAD * random.next_float();
    let lift = (random.next_float() - random.next_float()) * UPWARD;
    [
        f64::from(-sin_y * cos_x * THROW_POWER) + calcite_math::cos(f64::from(direction)) * f64::from(spread),
        f64::from(-sin_x * THROW_POWER + UPWARD + lift),
        f64::from(cos_y * cos_x * THROW_POWER) + calcite_math::sin(f64::from(direction)) * f64::from(spread),
    ]
}

pub(in crate::game) fn spawnable(stack: &ItemStack) -> bool {
    !stack.is_empty() && !stack.is_broken()
}

impl Game {
    pub(in crate::game) fn spawn_at_location(&mut self, level: usize, stack: ItemStack, position: [f64; 3]) {
        if !spawnable(&stack) {
            return;
        }
        if let Some(entity) = item_entity(&self.shared, position, None, stack, PICKUP_DELAY) {
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn spawn_struck_drop(&mut self, level: usize, stack: ItemStack, position: [f64; 3]) {
        if !spawnable(&stack) {
            return;
        }
        if let Some(mut entity) = item_entity(&self.shared, position, None, stack, PICKUP_DELAY) {
            entity.invulnerable_time = LIGHTNING_DROP_INVULNERABLE_TICKS;
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn throw_item(&mut self, level: usize, thrown: super::mob::Thrown) {
        if let Some(mut entity) = item_entity(&self.shared, thrown.position, Some(thrown.delta), thrown.stack, thrown.pickup_delay) {
            if let Behavior::Item(item) = &mut entity.behavior {
                item.thrower = Some(thrown.thrower);
            }
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn spawn_loose(&mut self, level: usize, stack: ItemStack, position: [f64; 3]) {
        if let Some(entity) = item_entity(&self.shared, position, None, stack, 0) {
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn player_drop(&mut self, giver: ConnectionId, drop: crate::game::play::PlayerDrop) {
        let Some(Listener::Play(player)) = self.peers.get_mut(&giver).map(|peer| &mut peer.listener) else { return };
        let (level, uuid) = (player.level_index(), player.uuid());
        let thrown = Dropped::Thrown { delta: throw_movement(player), from_hand: true };
        let Some(entity) = dropped_item(player, &self.shared, drop.stack.clone(), thrown) else { return };
        let item = entity.uuid;
        let Some(id) = self.admit_entity(level, entity, None) else { return };
        let allowed = !self.with_plugins(|vm, game| vm.cancel_drop(game, uuid, item))
            && self.entities[level].get(id).is_some_and(|e| !e.removed);
        let accepted = self.with_menu_actor(giver, |p, acting| {
            p.finish_player_drop(drop, allowed && p.level_index() == level, acting)
        }).unwrap_or(false);
        calcite_plugins::Worlds::finish_spawn(self, level, id, item, accepted);
    }

    pub(in crate::game) fn drop_from_player(&mut self, giver: ConnectionId, stack: ItemStack, dropped: Dropped) {
        let Some(Listener::Play(player)) = self.peers.get_mut(&giver).map(|peer| &mut peer.listener) else {
            return;
        };
        let level = player.level_index();
        if let Some(entity) = dropped_item(player, &self.shared, stack, dropped) {
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn drop_from_leaver(&mut self, leaver: &mut PlayListener, stack: ItemStack) {
        let delta = throw_movement(leaver);
        let dropped = Dropped::Thrown { delta, from_hand: false };
        if let Some(entity) = dropped_item(leaver, &self.shared, stack, dropped) {
            self.spawn_entity(leaver.level_index(), entity);
        }
    }
}

fn dropped_item(player: &mut PlayListener, shared: &Shared, stack: ItemStack, dropped: Dropped) -> Option<Entity> {
    if stack.is_empty() {
        return None;
    }
    let kind = entity_type_id(ITEM_ENTITY).expect("vanilla has item entities");
    let mut entity = create_entity(kind, shared.next_entity_id())?;
    let [x, y, z] = player.position();
    let owner = player.profile.id;
    entity.body.position = [x, y + player.eye_height(shared) - f64::from(HAND_OFFSET), z];
    entity.body.delta = match dropped {
        Dropped::Thrown { delta, .. } => delta,
        Dropped::Fake | Dropped::Owned => throw_movement(player),
    };
    let Behavior::Item(item) = &mut entity.behavior else {
        return None;
    };
    item.set_stack(&mut entity.data, stack);
    item.pickup_delay = DROP_PICKUP_DELAY;
    match dropped {
        Dropped::Fake => {
            item.pickup_delay = NEVER_PICK_UP;
            item.age = LIFETIME - 1;
        }
        Dropped::Owned => {
            item.pickup_delay = 0;
            item.target = Some(owner);
        }
        Dropped::Thrown { from_hand, .. } => {
            if from_hand {
                item.thrower = Some(owner);
            }
        }
    }
    Some(entity)
}
