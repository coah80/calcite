use crate::{
    Item,
    api::location::illegal,
    java::arg,
    vm::{Execution, Member, Result, Value},
};
use calcite_items::EquipmentSlot::{self, *};

pub(super) const EQUIPMENT: &str = "org/bukkit/inventory/EntityEquipment";
pub(in crate::api) const SLOTS: [(&str, EquipmentSlot); 8] = [
    ("HAND", MainHand),
    ("OFF_HAND", OffHand),
    ("FEET", Feet),
    ("LEGS", Legs),
    ("CHEST", Chest),
    ("HEAD", Head),
    ("BODY", Body),
    ("SADDLE", Saddle),
];

pub(in crate::api) fn slot(name: &str) -> Option<EquipmentSlot> {
    Some(match name {
        "ItemInMainHand" | "ItemInHand" | "MAINHAND" => MainHand,
        "ItemInOffHand" | "OFFHAND" => OffHand,
        "Helmet" => Head,
        "Chestplate" => Chest,
        "Leggings" => Legs,
        "Boots" => Feet,
        "Body" => Body,
        "Saddle" => Saddle,
        _ => SLOTS.iter().find(|(key, _)| *key == name)?.1,
    })
}

impl Execution<'_> {
    pub(in crate::api) fn equipment_slot(&self, value: Value) -> Result<EquipmentSlot> {
        if value == Value::Null {
            return Err(illegal("EquipmentSlot cannot be null"));
        }
        slot(self.text(value)?).ok_or_else(|| illegal("unknown equipment slot"))
    }

    pub(super) fn equipment_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let id = self.id(this)?;
        if m.name == "getHolder" {
            return self.entity_value(id).map(Some);
        }
        let setter = m.name.starts_with("set");
        let Some(property) = m
            .name
            .strip_prefix("get")
            .or_else(|| m.name.strip_prefix("set"))
        else {
            return Ok(None);
        };
        let chance = property.strip_suffix("DropChance");
        let (slot, offset) = match chance.unwrap_or(property) {
            "" | "Item" => (self.equipment_slot(arg(args, 0)?)?, 1),
            name => match slot(name) {
                Some(slot) => (slot, 0),
                None => return Ok(None),
            },
        };
        if chance.is_some() {
            let change = if setter {
                Some(arg(args, offset)?.float()?)
            } else {
                None
            };
            let value = self
                .server_mut()?
                .equipment_drop_chance(id, slot, change)
                .ok_or_else(|| illegal("drop chance requires a mob"))?;
            return Ok(Some(if setter {
                Value::Null
            } else {
                Value::Float(value)
            }));
        }
        if setter {
            let value = arg(args, offset)?;
            let item = if value == Value::Null {
                Item::empty()
            } else {
                self.item_data(value)?.clone()
            };
            let silent = args.get(offset + 1).is_some_and(|v| v.truth());
            self.server_mut()?
                .equipment_item(id, slot, Some(&item), silent)
                .ok_or_else(|| illegal("cannot equip item"))?;
            Ok(Some(Value::Null))
        } else {
            let item = self
                .server_mut()?
                .equipment_item(id, slot, None, false)
                .ok_or_else(|| illegal("equipment unavailable"))?;
            self.item_value(item).map(Some)
        }
    }
}
