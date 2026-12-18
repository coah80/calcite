use super::location::illegal;
use crate::java::arg;
use crate::Item;
use crate::vm::{Data, Execution, Member, Result, Value};
use calcite_data::{CraftedStack, CraftingRule, Ingredient, RecipeData};
use calcite_items::ItemStack;

pub(super) const SHAPED: &str = "org/bukkit/inventory/ShapedRecipe";
pub(super) const CHOICE: &str = "org/bukkit/inventory/RecipeChoice";
pub(super) const MATERIAL_CHOICE: &str = "org/bukkit/inventory/RecipeChoice$MaterialChoice";

pub(super) const SHAPELESS: &str = "org/bukkit/inventory/ShapelessRecipe";
pub(super) const RECIPE: &str = "org/bukkit/inventory/Recipe";

pub(super) fn native(class: &str) -> bool {
    matches!(class, SHAPED | SHAPELESS | RECIPE | CHOICE | MATERIAL_CHOICE | super::entities::OFFER)
}

impl Execution<'_> {
    fn material_choice(&mut self, ids: &[u32]) -> Result<Value> {
        let values = ids.iter().map(|&id| Value::Int(id as i32)).collect();
        self.allocate(MATERIAL_CHOICE, Data::Values(values))
    }

    fn crafting_recipe(&mut self, name: &str, rule: &CraftingRule, item: Option<u32>) -> Result<Value> {
        let (class, result) = match rule {
            CraftingRule::Shaped { result, .. } => (SHAPED, result),
            CraftingRule::Shapeless { result, .. } => (SHAPELESS, result),
            _ => return Ok(Value::Null),
        };
        if item.is_some_and(|id| id != result.item) {
            return Ok(Value::Null);
        }
        let patch = ItemStack::wire_patch(&result.patch).map_err(|_| illegal("invalid recipe patch"))?;
        let stack = ItemStack::new(result.item, result.count, patch);
        let output = self.item_value(Item::from_stack(&stack).ok_or_else(|| illegal("invalid recipe result"))?)?;
        let recipe = self.new_object(class)?;
        let ingredients = match rule {
            CraftingRule::Shaped { slots, width, .. } => {
                let mut choices = Vec::new();
                let mut rows = Vec::new();
                for row in slots.chunks(*width) {
                    let mut shape = String::new();
                    for slot in row {
                        if let Some(ids) = slot {
                            let symbol = b'a' + choices.len() as u8;
                            let letter = self.boxed("java/lang/Character", Value::Int(symbol.into()))?;
                            choices.push((letter, self.material_choice(ids)?));
                            shape.push(symbol as char);
                        } else {
                            shape.push(' ');
                        }
                    }
                    rows.push(self.string(shape)?);
                }
                let shape = self.allocate("[Ljava/lang/String;", Data::Values(rows))?;
                self.put(recipe, "shape", shape)?;
                self.allocate("java/util/LinkedHashMap", Data::Map(choices))?
            }
            CraftingRule::Shapeless { ingredients, .. } => {
                let choices = ingredients.iter().map(|ids| self.material_choice(ids)).collect::<Result<_>>()?;
                self.list(choices)?
            }
            _ => return Ok(Value::Null),
        };
        let key = self.key(name)?;
        self.put(recipe, "key", key)?;
        self.put(recipe, "result", output)?;
        self.put(recipe, "ingredients", ingredients)?;
        Ok(recipe)
    }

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
            "getRecipe" => {
                let data = calcite_data::recipes();
                let key = first()?;
                let Some(id) = data.id_of(self.text(key)?) else { return Ok(Some(Value::Null)) };
                self.crafting_recipe(&data.recipe(id).name, data.rule(id), None)?
            }
            "getRecipesFor" => {
                let item = self.item_data(first()?)?.stack().ok_or_else(|| illegal("invalid recipe result"))?;
                let data = calcite_data::recipes();
                self.charge(data.rules.len())?;
                let mut found = Vec::new();
                for (entry, rule) in data.recipes.iter().zip(&data.rules) {
                    let recipe = self.crafting_recipe(&entry.name, rule, Some(item.item))?;
                    if recipe != Value::Null {
                        found.push(recipe);
                    }
                }
                self.list(found)?
            }
            "getChoiceList" => self.list(self.vm.heap.values(self.field(this, "ingredients"))?.to_vec())?,
            "getChoiceMap" => {
                let choices = self.pairs(self.field(this, "ingredients"))?.to_vec();
                self.allocate("java/util/LinkedHashMap", Data::Map(choices))?
            }
            "getShape" => {
                let shape = self.vm.heap.values(self.field(this, "shape"))?.to_vec();
                self.allocate("[Ljava/lang/String;", Data::Values(shape))?
            }
            "getItemStack" if self.vm.heap.class(this)? == MATERIAL_CHOICE => {
                let id = arg(&self.vm.heap.values(this)?, 0)?.int()? as u32;
                let stack = ItemStack::new(id, 1, Default::default());
                self.item_value(Item::from_stack(&stack).ok_or_else(|| illegal("invalid ingredient"))?)?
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
                    let choice = self.material_choice(&[id])?;
                    self.add_element(list, choice, false)?;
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
                    .map(|&choice| {
                        let ids = self.vm.heap.values(choice)?.iter()
                            .map(|value| value.int().map(|id| id as u32)).collect::<Result<Vec<_>>>()?;
                        Ok(Ingredient::from(ids))
                    })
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
