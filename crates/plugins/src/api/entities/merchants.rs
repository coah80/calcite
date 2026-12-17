use crate::Item;
use crate::api::location::illegal;
use crate::vm::{Execution, Member, Result, Value};
use calcite_nbt::Tag;

pub(in crate::api) const OFFER: &str = "org/bukkit/inventory/MerchantRecipe";

impl Execution<'_> {
    pub(super) fn merchant_api(&mut self, m: Member<'_>, this: Value) -> Result<Option<Value>> {
        let id = self.id(this)?;
        let result = match m.name {
            "isTrading" => self.server()?.trading_player(id).is_some().into(),
            "getTrader" => match self.server()?.trading_player(id) {
                Some(player) => self.entity_value(player)?,
                None => Value::Null,
            },
            "getRecipes" => {
                let data = self.server_mut()?.merchant_offers(id).unwrap_or_default();
                let mut values = Vec::new();
                for offer in data.list("Recipes").unwrap_or_default() {
                    let Tag::Compound(offer) = offer else {
                        return Err(illegal("invalid merchant offer"));
                    };
                    let value = self.new_object(OFFER)?;
                    let sold = offer
                        .compound("sell")
                        .ok_or_else(|| illegal("missing merchant result"))?;
                    let result = self.item_value(Item::from_nbt(sold)?)?;
                    self.put(value, "result", result)?;
                    self.put(value, "uses", Value::Int(offer.int("uses").unwrap_or(0)))?;
                    self.put(
                        value,
                        "maxUses",
                        Value::Int(offer.int("maxUses").unwrap_or(4)),
                    )?;
                    values.push(value);
                }
                self.list(values)?
            }
            _ => {
                let Some(tag) = self.server()?.entity_snapshot(id) else {
                    return Ok(None);
                };
                let Some(data) = tag.compound("VillagerData") else {
                    return Ok(None);
                };
                match m.name {
                    "getProfession" => self.registry_entry(
                        "org/bukkit/entity/Villager$Profession",
                        data.string("profession").unwrap_or("minecraft:none"),
                    )?,
                    "getVillagerType" => self.registry_entry(
                        "org/bukkit/entity/Villager$Type",
                        data.string("type").unwrap_or("minecraft:plains"),
                    )?,
                    "getVillagerLevel" => Value::Int(data.int("level").unwrap_or(1)),
                    "getVillagerExperience" => Value::Int(tag.int("Xp").unwrap_or(0)),
                    _ => return Ok(None),
                }
            }
        };
        Ok(Some(result))
    }
}
