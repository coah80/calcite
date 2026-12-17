use calcite_data::{ValueFilter, ValueScene, modify_value};

use crate::behavior::normalized;
use crate::components::id_of;
use crate::stack::ItemStack;
use crate::value::Value;

const DAMAGE: &str = "minecraft:damage";
const WEAPON: &str = "minecraft:weapon";
const ITEM_DAMAGE: &str = "minecraft:item_damage";

impl ItemStack {
    pub fn max_damage(&self) -> i32 {
        self.max_damage_or_zero()
    }

    pub fn weapon_wear(&self) -> Option<i32> {
        match self.component(WEAPON)?.field(0) {
            Value::Int(wear) => Some(*wear),
            _ => Some(0),
        }
    }

    pub fn disable_blocking_seconds(&self) -> f32 {
        match self.component(WEAPON).map(|weapon| weapon.field(1)) {
            Some(Value::Float(seconds)) => *seconds,
            _ => 0.0,
        }
    }

    pub fn next_damage_will_break(&self) -> bool {
        self.is_damageable() && self.damage_value() >= self.max_damage() - 1
    }

    pub fn set_damage_value(&mut self, damage: i32) {
        let id = id_of(DAMAGE).expect("vanilla has the damage component");
        let value = Some(Value::Int(damage.clamp(0, self.max_damage().max(0))));
        let mut patch = std::mem::take(&mut self.patch);
        match patch.0.iter_mut().find(|(existing, _)| *existing == id) {
            Some(entry) => entry.1 = value,
            None => patch.0.push((id, value)),
        }
        self.patch = normalized(self.item, patch);
    }

    pub fn durability_change(&self, amount: i32, filter: &mut dyn ValueFilter) -> i32 {
        let scene = ValueScene { tool: Some(self.item), ..ValueScene::default() };
        modify_value(&self.enchantments(), ITEM_DAMAGE, &scene, filter, amount as f32) as i32
    }

    pub fn hurt_and_break_unowned(&mut self, amount: i32, filter: &mut dyn ValueFilter) -> bool {
        if !self.is_damageable() {
            return false;
        }
        let amount = if amount > 0 { self.durability_change(amount, filter) } else { amount };
        if amount == 0 {
            return false;
        }
        self.set_damage_value(self.damage_value().saturating_add(amount));
        let broken = self.is_broken();
        if broken {
            self.count -= 1;
        }
        broken
    }
}

const REPAIRABLE: &str = "minecraft:repairable";
const ITEM_REGISTRY: &str = "minecraft:item";

impl ItemStack {
    pub fn is_valid_repair_item(&self, addition: &ItemStack) -> bool {
        let Some(Value::Record(fields)) = self.component(REPAIRABLE) else {
            return false;
        };
        match fields.first() {
            Some(Value::List(items)) => items.contains(&Value::Reference(addition.item)),
            Some(Value::Named(tag)) => crate::registry_tag(ITEM_REGISTRY, tag).is_some_and(|items| items.contains(&addition.item)),
            Some(Value::Reference(item)) => *item == addition.item,
            _ => false,
        }
    }
}
