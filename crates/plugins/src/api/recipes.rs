use super::location::illegal;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use calcite_data::{CraftedStack, Ingredient, RecipeData};

pub(super) const SHAPELESS: &str = "org/bukkit/inventory/ShapelessRecipe";
pub(super) const RECIPE: &str = "org/bukkit/inventory/Recipe";

impl Execution<'_> {
    pub(super) fn recipe_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" if m.class == SHAPELESS => {
                let result = self.item_value(self.item_data(arg(args, 1)?)?.clone())?;
                let ingredients = self.list(Vec::new())?;
                self.put(this, "key", first()?)?;
                self.put(this, "result", result)?;
                self.put(this, "ingredients", ingredients)?;
                Value::Null
            }
            "getUses" => self.field(this, "uses"),
            "getMaxUses" => self.field(this, "maxUses"),
            "getKey" => self.field(this, "key"),
            "getResult" => self.item_value(self.item_data(self.field(this, "result"))?.clone())?,
            "addIngredient" if m.descriptor.contains("Lorg/bukkit/Material;") => {
                let (count, material) = match args {
                    [material] => (1, *material),
                    [Value::Int(count), material] => (*count, *material),
                    _ => return Ok(None),
                };
                let list = self.field(this, "ingredients");
                if !(1..=9).contains(&count)
                    || self.vm.heap.values(list)?.len() + count as usize > 9
                {
                    return Err(illegal("invalid shapeless recipe size"));
                }
                let id = calcite_data::entry_id("minecraft:item", &self.material_key(material)?)
                    .filter(|id| *id != 0)
                    .ok_or_else(|| illegal("invalid ingredient"))?;
                for _ in 0..count {
                    self.add_element(list, Value::Int(id as i32), false)?;
                }
                this
            }
            "addRecipe" if self.vm.heap.class(first()?)? == SHAPELESS => {
                let recipe = first()?;
                let key = self.text(self.field(recipe, "key"))?.to_owned();
                let stack = self
                    .item_data(self.field(recipe, "result"))?
                    .stack()
                    .ok_or_else(|| illegal("invalid recipe result"))?;
                let ingredients = self
                    .vm
                    .heap
                    .values(self.field(recipe, "ingredients"))?
                    .iter()
                    .map(|value| Ok(Ingredient::from([value.int()? as u32])))
                    .collect::<Result<Box<[_]>>>()?;
                let patch = calcite_items::wire_patch_bytes(&stack.patch).into_boxed_slice();
                self.charge(patch.len() + ingredients.len())?;
                let added = RecipeData::add_shapeless(
                    &key,
                    ingredients,
                    CraftedStack {
                        item: stack.item,
                        count: stack.count,
                        patch,
                    },
                );
                if added {
                    self.vm.bindings.recipes.insert(key, self.principal);
                }
                added.into()
            }
            "removeRecipe" => {
                let key = self.text(first()?)?.to_owned();
                (self.vm.bindings.recipes.remove(&key).is_some()
                    && RecipeData::remove_shapeless(&key))
                .into()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
