use std::sync::LazyLock;

use calcite_items::{EquipmentSlot, ItemStack, Value};

use super::super::PlayListener;
use crate::game::Shared;
use crate::game::enchanted::{entity_scene, item_scene, weapon_value};
use crate::game::enchanted_conditions::{entity_checks, tool_checks};
use crate::game::entities::player_kind;
use crate::game::entities::arrow::{ArrowKind, Pickup, set_crit, set_pierce_level};
use crate::game::entities::{Behavior, Entity, create_entity, default_stack};

const ITEMS: &str = "minecraft:item";
const ARROW_TAG: &str = "minecraft:arrows";
const ARROW: &str = "minecraft:arrow";
const FIREWORK_ROCKET: &str = "minecraft:firework_rocket";
const INTANGIBLE: &str = "minecraft:intangible_projectile";
const HAND_DROP: f32 = 0.1;

static ROCKET: LazyLock<u32> = LazyLock::new(|| calcite_data::registry(ITEMS).and_then(|items| items.id_of(FIREWORK_ROCKET)).expect("vanilla has rockets") as u32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Arrows,
    ArrowsOrRockets,
}

pub(crate) struct BowShot {
    pub weapon: ItemStack,
    pub projectile: ItemStack,
    pub hand: EquipmentSlot,
    pub power: f32,
    pub wear: i32,
    pub crossbow: bool,
}

impl crate::game::Game {
    pub(in crate::game) fn player_shot(&mut self, id: crate::messages::ConnectionId, level: usize, entity: Entity, shot: BowShot) {
        use crate::game::play::{scores::Scores, wear::Wear};
        let Some(player) = self.player(id) else { return };
        let used = shot.projectile.component(INTANGIBLE).is_none();
        let info = calcite_plugins::world_events::Shot { shooter: player.uuid(), projectile: entity.uuid, bow: &shot.weapon, ammo: &shot.projectile, offhand: shot.hand == EquipmentSlot::OffHand, force: shot.power, consume: used };
        let fired = self.shoot_bow(level, entity, info);
        let Some(peer) = self.peers.get_mut(&id) else { return };
        let crate::game::Listener::Play(player) = &mut peer.listener else { return };
        if player.inventory.item_by_slot(shot.hand).is_none_or(|s| s.item != shot.weapon.item) { return; }
        let Some(mut weapon) = player.inventory.set_item_by_slot(shot.hand, None) else { return };
        if shot.crossbow {
            if fired.is_none() || fired == Some(false) && used {
                let mut charged = weapon.charged_projectiles();
                charged.push(shot.projectile);
                weapon.set_charged_projectiles(&charged);
            }
        } else if fired == Some(true) && let Some((slot, ammo)) = player.find_ammo(Held::Arrows) && ammo.item == shot.projectile.item {
            player.take_ammo(&slot, shot.projectile.count);
        }
        let mut others = Vec::new();
        if fired.is_some() {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.hurt_and_break(&mut weapon, shot.wear, shot.hand, &mut Wear { shared: &mut self.shared, commands: &peer.commands, scores: &mut scores });
        }
        player.inventory.set_item_by_slot(shot.hand, Some(weapon));
        self.broadcast_from(id, &others);
    }
}

pub enum AmmoSlot {
    Hand(EquipmentSlot),
    Container(usize),
    Infinite,
}

pub fn is_arrow(stack: &ItemStack) -> bool {
    !stack.is_empty() && calcite_data::tagged(ITEMS, ARROW_TAG, stack.item)
}

pub fn is_rocket(stack: &ItemStack) -> bool {
    !stack.is_empty() && stack.item == *ROCKET
}

impl Held {
    fn accepts(self, stack: &ItemStack) -> bool {
        is_arrow(stack) || (self == Held::ArrowsOrRockets && is_rocket(stack))
    }
}

impl PlayListener {
    pub(super) fn find_ammo(&self, held: Held) -> Option<(AmmoSlot, ItemStack)> {
        for hand in [EquipmentSlot::OffHand, EquipmentSlot::MainHand] {
            if let Some(stack) = self.inventory.item_by_slot(hand).filter(|stack| held.accepts(stack)) {
                return Some((AmmoSlot::Hand(hand), stack.clone()));
            }
        }
        for slot in 0..self.inventory.size() {
            if let Some(stack) = self.inventory.get(slot).filter(|stack| is_arrow(stack)) {
                return Some((AmmoSlot::Container(slot), stack.clone()));
            }
        }
        let arrow = default_stack(ARROW)?;
        self.has_infinite_materials().then_some((AmmoSlot::Infinite, arrow))
    }

    fn take_ammo(&mut self, slot: &AmmoSlot, amount: i32) -> ItemStack {
        let stack = match slot {
            AmmoSlot::Hand(hand) => self.inventory.item_by_slot(*hand).cloned(),
            AmmoSlot::Container(index) => self.inventory.get(*index).cloned(),
            AmmoSlot::Infinite => None,
        };
        let Some(mut stack) = stack else {
            return default_stack(ARROW).expect("vanilla has arrows");
        };
        let used = stack.split(amount);
        let left = Some(stack).filter(|stack| !stack.is_empty());
        match slot {
            AmmoSlot::Hand(hand) => {
                self.inventory.set_item_by_slot(*hand, left);
            }
            AmmoSlot::Container(index) => self.inventory.set(*index, left),
            AmmoSlot::Infinite => {}
        }
        used
    }

    pub(super) fn wielder_value(&mut self, weapon: &ItemStack, kind: &str, shared: &Shared, value: f32) -> f32 {
        let facts = calcite_data::reads_loot(&weapon.enchantments(), kind).then(|| self.loot_facts(shared));
        let position = self.position();
        let mut filter = entity_checks(&shared.world.levels[self.level], (facts, position), &mut self.random);
        weapon_value(weapon, kind, &entity_scene(player_kind()), &mut filter, value)
    }

    pub(super) fn draw(&mut self, weapon: &ItemStack, slot: AmmoSlot, ammo: ItemStack, shared: &Shared, defer: bool) -> Vec<ItemStack> {
        let count = (self.wielder_value(weapon, "minecraft:projectile_count", shared, 1.0) as i32).max(0);
        let place = &shared.world.levels[self.level];
        let mut drawn = Vec::new();
        for index in 0..count {
            let free = index > 0 || self.has_infinite_materials();
            let used = if free { 0 } else { weapon_value(weapon, "minecraft:ammo_use", &item_scene(ammo.item), &mut tool_checks(place, &ammo), 1.0) as i32 };
            if used > ammo.count {
                continue;
            }
            if used == 0 {
                let mut copy = ammo.copy_with_count(1);
                copy.set_component(INTANGIBLE, Value::Unit);
                drawn.push(copy);
                continue;
            }
            let taken = if defer { ammo.copy_with_count(used) } else { self.take_ammo(&slot, used) };
            if !taken.is_empty() {
                drawn.push(taken);
            }
        }
        drawn
    }

    pub(super) fn create_arrow(&self, weapon: &ItemStack, projectile: &ItemStack, crit: bool, shared: &Shared) -> Option<Entity> {
        let kind = ArrowKind::of_item(projectile.item).unwrap_or(ArrowKind::Arrow);
        let mut entity = create_entity(kind.entity(), shared.next_entity_id())?;
        let [x, y, z] = self.movement.body.position;
        entity.body.position = [x, y + self.eye_height(shared) - f64::from(HAND_DROP), z];
        let item = projectile.clone();
        let intangible = item.component(INTANGIBLE).is_some();
        let pierce = (weapon_value(weapon, "minecraft:projectile_piercing", &item_scene(projectile.item), &mut tool_checks(&shared.world.levels[self.level], projectile), 0.0) as i32).max(0);
        if let Behavior::Arrow(state) = &mut entity.behavior {
            state.set_item(&mut entity.data, &item);
            state.pick_up_components(&item);
            if intangible {
                state.pickup = Pickup::CreativeOnly;
            }
            state.set_player_owner(self.uuid(), self.entity_id);
            state.weapon = Some(weapon.clone());
        }
        if pierce > 0 {
            set_pierce_level(&mut entity.data, pierce as u8);
        }
        if crit {
            set_crit(&mut entity.data, true);
        }
        Some(entity)
    }
}

