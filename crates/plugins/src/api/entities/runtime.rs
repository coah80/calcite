use crate::api::{
    PLAYER,
    inventory::{MATERIAL, material_id},
    keys::{ADVENTURE_KEY, KEY},
    location::illegal,
};
use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};
use crate::{ArrowSetting, CooldownGroup, EntitySetting, Item};

fn setting(method: &str) -> Option<EntitySetting> {
    use EntitySetting::*;
    Some(match method {
        "hasGravity" | "setGravity" => Gravity,
        "isPersistent" | "setPersistent" => Persistent,
        "isVisibleByDefault" | "setVisibleByDefault" => VisibleByDefault,
        "getRemoveWhenFarAway" | "setRemoveWhenFarAway" => RemoveWhenFarAway,
        "hasAI" | "setAI" => Ai,
        "isCollidable" | "setCollidable" => Collidable,
        "getCanPickupItems" | "setCanPickupItems" => PickupItems,
        "isAdult" | "setBaby" | "setAdult" => Adult,
        "isTamed" | "setTamed" => Tamed,
        "isAngry" | "setAngry" => Angry,
        "isScreaming" | "setScreaming" => Screaming,
        "isIncendiary" | "setIsIncendiary" => Incendiary,
        _ => return None,
    })
}

pub(super) fn unavailable() -> Fault {
    Fault::new("java/lang/IllegalStateException", "entity unavailable")
}

impl Execution<'_> {
    fn cooldown_api(&mut self, id: u128, method: &str, args: &[Value]) -> Result<Value> {
        let input = arg(args, 0)?;
        let stack;
        let key;
        let group = match self.vm.heap.class(input)? {
            KEY | ADVENTURE_KEY => {
                key = self.text(input)?.to_owned();
                CooldownGroup::Key(&key)
            }
            class => {
                let item;
                let source = if class == MATERIAL {
                    item = Item {
                        kind: material_id(self.text(input)?),
                        amount: 1,
                        encoded: Vec::new(),
                    };
                    &item
                } else {
                    self.item_data(input)?
                };
                stack = source.stack().ok_or_else(|| illegal("expected an item"))?;
                CooldownGroup::Item(&stack)
            }
        };
        if method == "setCooldown" {
            let ticks = arg(args, 1)?.int()?;
            if ticks < 0 {
                return Err(illegal("negative cooldown"));
            }
            self.server_mut()?
                .set_item_cooldown(id, group, ticks)
                .then_some(Value::Null)
                .ok_or_else(unavailable)
        } else {
            let ticks = self
                .server()?
                .item_cooldown(id, group)
                .ok_or_else(unavailable)?;
            Ok(if method == "hasCooldown" {
                (ticks > 0).into()
            } else {
                Value::Int(ticks)
            })
        }
    }

    fn arrow_property(&mut self, id: u128, name: &str, args: &[Value]) -> Result<Value> {
        let property = match name {
            "setPierceLevel" | "getPierceLevel" => ArrowSetting::Pierce,
            "setPickupStatus" | "getPickupStatus" => ArrowSetting::Pickup,
            _ => ArrowSetting::Knockback,
        };
        let change = if name.starts_with("set") {
            let arg = arg(args, 0)?;
            let value = match property {
                ArrowSetting::Pickup => self.field(arg, "ordinal").int()?,
                _ => arg.int()?,
            };
            if value < 0 || matches!(property, ArrowSetting::Pierce) && value > 127 {
                return Err(illegal("arrow value out of range"));
            }
            Some(value)
        } else {
            None
        };
        let result = self
            .server_mut()?
            .arrow_setting(id, property, change)
            .ok_or_else(unavailable)?;
        if change.is_some() {
            return Ok(Value::Null);
        }
        if matches!(property, ArrowSetting::Pickup) {
            self.enum_at("org/bukkit/entity/AbstractArrow$PickupStatus", result)
        } else {
            Ok(Value::Int(result))
        }
    }

    pub(super) fn runtime_entity(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let Ok(class) = self.vm.heap.class(this) else {
            return Ok(None);
        };
        if !self.is_entity_class(class) {
            return Ok(None);
        }
        if let Some(property) = setting(m.name) {
            let change = match m.name {
                "setBaby" => Some(false),
                "setAdult" => Some(true),
                name if name.starts_with("set") => Some(arg(args, 0)?.truth()),
                _ => None,
            };
            let id = self.id(this)?;
            let result = self
                .server_mut()?
                .entity_setting(id, property, change)
                .ok_or_else(unavailable)?;
            return Ok(Some(if change.is_some() {
                Value::Null
            } else {
                result.into()
            }));
        }
        let result = match m.name {
            "hasCooldown" | "getCooldown" | "setCooldown" if class == PLAYER => {
                self.cooldown_api(self.id(this)?, m.name, args)?
            }
            "launchProjectile" => self.launch_projectile(this, m, args)?,
            "getPierceLevel"
            | "setPierceLevel"
            | "getPickupStatus"
            | "setPickupStatus"
            | "getKnockbackStrength"
            | "setKnockbackStrength" => self.arrow_property(self.id(this)?, m.name, args)?,
            "getFireworkMeta" | "setFireworkMeta" => {
                let id = self.id(this)?;
                let item = if m.name == "setFireworkMeta" {
                    let item = self.item_data(arg(args, 0)?)?.clone();
                    if item.kind != "minecraft:firework_rocket" {
                        return Err(illegal("expected firework rocket meta"));
                    }
                    Some(item)
                } else {
                    None
                };
                let result = self
                    .server_mut()?
                    .firework_item(id, item)
                    .ok_or_else(unavailable)?;
                if m.name == "getFireworkMeta" {
                    self.meta_value(result)?
                } else {
                    Value::Null
                }
            }
            "swingMainHand" | "swingOffHand" => {
                let id = self.id(this)?;
                if !self.server_mut()?.swing_hand(id, m.name == "swingOffHand") {
                    return Err(unavailable());
                }
                Value::Null
            }
            _ => return self.entity_variant(m, this, args),
        };
        Ok(Some(result))
    }
}
