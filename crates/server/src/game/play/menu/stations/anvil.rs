use calcite_data::{Block, enchantment_rules};
use calcite_java::character::is_blank;
use calcite_items::{ItemStack, Value};
use calcite_random::RandomSource;

use super::super::super::{CREATIVE, PlayListener};
use super::super::Acting;
use super::enchantments::{can_store, compatible, is_book, set};
use super::grindstone::increased_repair_cost;
use crate::game::component::{self, Component};
use crate::game::item_display::hover_name;
use crate::world::blocks::{UPDATE_ALL, UPDATE_CLIENTS};
use crate::world::interaction::value;

const REPAIR_COST: &str = "minecraft:repair_cost";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
const CUSTOM_NAME: &str = "minecraft:custom_name";
const DAMAGE: &str = "minecraft:damage";
const MAX_NAME_LENGTH: usize = 50;
const FACING: &str = "facing";
const AIR: &str = "minecraft:air";
const TOO_EXPENSIVE: i32 = 40;
const DURABILITY_BONUS_PERCENT: i32 = 12;
const DAMAGE_CHANCE: f32 = 0.12;
const ANVIL_DESTROYED: i32 = 1029;
const ANVIL_USED: i32 = 1030;
const DAMAGED_ANVILS: [(&str, Option<&str>); 3] = [
    ("minecraft:anvil", Some("minecraft:chipped_anvil")),
    ("minecraft:chipped_anvil", Some("minecraft:damaged_anvil")),
    ("minecraft:damaged_anvil", None),
];

struct Priced {
    broadcast: bool,
    result: Option<ItemStack>,
    cost: i32,
    repair_count: i32,
    only_renaming: bool,
}

fn repair_cost(stack: Option<&ItemStack>) -> i32 {
    match stack.and_then(|stack| stack.component(REPAIR_COST)) {
        Some(Value::Int(cost)) => *cost,
        _ => 0,
    }
}

fn valid_repair_item(input: &ItemStack, addition: &ItemStack) -> bool {
    input.is_valid_repair_item(addition)
}

fn set_damage(stack: &mut ItemStack, damage: i32) {
    let damage = damage.clamp(0, stack.max_damage_or_zero());
    stack.set_component(DAMAGE, Value::Int(damage));
}

fn failed() -> Priced {
    Priced {
        broadcast: false,
        result: None,
        cost: 0,
        repair_count: 0,
        only_renaming: false,
    }
}

fn price(input: Option<&ItemStack>, addition: Option<&ItemStack>, name: Option<&str>, creative: bool) -> Priced {
    let Some(input) = input.filter(|input| can_store(input)) else {
        return failed();
    };
    let mut result = input.clone();
    let mut enchantments = result.enchantments_for_crafting();
    let tax = i64::from(repair_cost(Some(input))) + i64::from(repair_cost(addition));
    let mut price = 0;
    let mut repair_count = 0;
    if let Some(addition) = addition {
        let using_book = addition.component(STORED_ENCHANTMENTS).is_some();
        if result.is_damageable() && valid_repair_item(input, addition) {
            let mut amount = result.damage_value().min(result.max_damage_or_zero() / 4);
            if amount <= 0 {
                return failed();
            }
            while amount > 0 && repair_count < addition.count {
                let damage = result.damage_value() - amount;
                set_damage(&mut result, damage);
                price += 1;
                amount = result.damage_value().min(result.max_damage_or_zero() / 4);
                repair_count += 1;
            }
        } else {
            if !using_book && (result.item != addition.item || !result.is_damageable()) {
                return failed();
            }
            if result.is_damageable() && !using_book {
                let left = |stack: &ItemStack| stack.max_damage_or_zero() - stack.damage_value();
                let bonus = left(addition) + result.max_damage_or_zero() * DURABILITY_BONUS_PERCENT / 100;
                let damage = (result.max_damage_or_zero() - (left(input) + bonus)).max(0);
                if damage < result.damage_value() {
                    set_damage(&mut result, damage);
                    price += 2;
                }
            }
            let (mut any_compatible, mut any_incompatible) = (false, false);
            for (enchantment, level) in addition.enchantments_for_crafting() {
                let current = enchantments.iter().find(|(known, _)| *known == enchantment).map_or(0, |(_, level)| *level);
                let mut level = if current == level { level + 1 } else { level.max(current) };
                let mut fits = input.can_enchant(enchantment) || creative || is_book(input);
                for &(other, _) in &enchantments {
                    if other != enchantment && !compatible(enchantment, other) {
                        fits = false;
                        price += 1;
                    }
                }
                if !fits {
                    any_incompatible = true;
                    continue;
                }
                any_compatible = true;
                let rule = enchantment_rules(enchantment);
                level = level.min(rule.max_level);
                match enchantments.iter_mut().find(|(known, _)| *known == enchantment) {
                    Some(entry) => entry.1 = level,
                    None => enchantments.push((enchantment, level)),
                }
                let fee = if using_book { (rule.anvil_cost / 2).max(1) } else { rule.anvil_cost };
                price += fee * level;
                if input.count > 1 {
                    price = TOO_EXPENSIVE;
                }
            }
            if any_incompatible && !any_compatible {
                return failed();
            }
        }
    }
    let mut naming = 0;
    match name.filter(|name| !is_blank(name)) {
        Some(name) => {
            if name != calcite_protocol::plain_text(&hover_name(input)) {
                naming = 1;
                price += 1;
                result.set_component(CUSTOM_NAME, Value::Nbt(component::encode(&Component::literal(name.to_owned()))));
            }
        }
        None if input.component(CUSTOM_NAME).is_some() => {
            naming = 1;
            price += 1;
            result.remove_component(CUSTOM_NAME);
        }
        None => {}
    }
    let mut cost = if price <= 0 { 0 } else { (tax + i64::from(price)).clamp(0, i64::from(i32::MAX)) as i32 };
    let mut only_renaming = false;
    if naming == price && naming > 0 {
        cost = cost.min(TOO_EXPENSIVE - 1);
        only_renaming = true;
    }
    let mut result = (price > 0 && (cost < TOO_EXPENSIVE || creative)).then_some(result);
    if let Some(result) = &mut result {
        let mut base = repair_cost(Some(result)).max(repair_cost(addition));
        if naming != price || naming == 0 {
            base = increased_repair_cost(base);
        }
        result.set_component(REPAIR_COST, Value::Int(base));
        set(result, &enchantments);
    }
    Priced {
        broadcast: true,
        result,
        cost,
        repair_count,
        only_renaming,
    }
}

impl PlayListener {
    pub(super) fn anvil_may_pickup(&self) -> bool {
        let cost = self.menus.active().contents.station.cost;
        (self.game_mode == CREATIVE || self.vitals.experience().1 >= cost) && cost > 0
    }

    pub(super) fn anvil_changed(&mut self, acting: &mut Acting) {
        let creative = self.game_mode == CREATIVE;
        let state = &self.menus.active().contents.station;
        let priced = price(self.input(0), self.input(1), state.item_name.as_deref(), creative);
        let state = self.state();
        state.cost = priced.cost;
        state.repair_count = priced.repair_count;
        state.only_renaming = priced.only_renaming;
        let broadcast = priced.broadcast;
        self.set_product(priced.result);
        if acting.shared.inventory_hooks.anvil {
            acting.anvil = Some(self.active_menu_id());
        } else if broadcast {
            self.broadcast_open_menu(acting);
        }
    }

    pub(super) fn anvil_rename(&mut self, name: &str, acting: &mut Acting) {
        let filtered: String = name.chars().filter(|&c| c != '\u{a7}' && c >= ' ' && c != '\u{7f}').collect();
        if filtered.encode_utf16().count() > MAX_NAME_LENGTH || self.state().item_name.as_deref() == Some(&filtered) {
            return;
        }
        self.state().item_name = Some(filtered);
        self.anvil_changed(acting);
    }

    pub(super) fn take_repaired(&mut self, acting: &mut Acting) {
        let Some((pos, _)) = self.station() else {
            return;
        };
        let creative = self.game_mode == CREATIVE;
        if !creative {
            let cost = self.state().cost;
            self.give_experience_levels(-cost);
        }
        let (repair_count, only_renaming) = (self.state().repair_count, self.state().only_renaming);
        if repair_count > 0 {
            match self.input(1).cloned() {
                Some(mut addition) if addition.count > repair_count => {
                    addition.count -= repair_count;
                    self.set_input(1, Some(addition), acting);
                }
                _ => self.set_input(1, None, acting),
            }
        } else if !only_renaming {
            self.set_input(1, None, acting);
        }
        self.state().cost = 0;
        let renamed = self.state().item_name.clone().filter(|name| !is_blank(name));
        if let Some(name) = renamed
            && self.input(0).is_some_and(|input| calcite_protocol::plain_text(&hover_name(input)) != name)
        {
            acting.named.push(name);
        }
        self.set_input(0, None, acting);
        let state = acting.world_level().block(pos);
        let anvil = DAMAGED_ANVILS.iter().find(|(name, _)| *name == state.block().name());
        let damaged = anvil.is_some() && !creative && self.random().next_float() < DAMAGE_CHANCE;
        match anvil.filter(|_| damaged) {
            Some((_, Some(next))) => {
                let block = Block::from_name(next).expect("vanilla has damaged anvils");
                let facing = value(state, FACING).unwrap_or_default();
                let next = block.default_state().with_named(FACING, facing).unwrap_or(block.default_state());
                acting.world_level_mut().set_block(pos, next, UPDATE_CLIENTS);
                self.station_event(pos, ANVIL_USED, acting);
            }
            Some((_, None)) => {
                let air = Block::from_name(AIR).expect("vanilla has air").default_state();
                acting.world_level_mut().set_block(pos, air, UPDATE_ALL);
                self.station_event(pos, ANVIL_DESTROYED, acting);
            }
            None => self.station_event(pos, ANVIL_USED, acting),
        }
    }
}
