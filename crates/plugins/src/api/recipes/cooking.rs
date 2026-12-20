use super::super::location::illegal;
use super::{EXACT_CHOICE, MATERIAL_CHOICE};
use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};
use calcite_data::{CookingKind, CookingRecipe, RecipeData, StationInput, StonecutterRecipe};
use calcite_java_core::uuid;

pub(in crate::api) const COOKING: &str = "org/bukkit/inventory/CookingRecipe";
pub(in crate::api) const FURNACE: &str = "org/bukkit/inventory/FurnaceRecipe";
pub(in crate::api) const BLASTING: &str = "org/bukkit/inventory/BlastingRecipe";
pub(in crate::api) const SMOKING: &str = "org/bukkit/inventory/SmokingRecipe";
pub(in crate::api) const CAMPFIRE: &str = "org/bukkit/inventory/CampfireRecipe";
pub(in crate::api) const STONECUTTING: &str = "org/bukkit/inventory/StonecuttingRecipe";
const CATEGORY: &str = "org/bukkit/inventory/recipe/CookingBookCategory";
const DEFAULT_COOKING_TIME: i32 = 200;
const KINDS: [(&str, CookingKind); 4] = [
    (FURNACE, CookingKind::Smelting),
    (BLASTING, CookingKind::Blasting),
    (SMOKING, CookingKind::Smoking),
    (CAMPFIRE, CookingKind::Campfire),
];

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        COOKING | FURNACE | BLASTING | SMOKING | CAMPFIRE | STONECUTTING
    )
}

pub(super) fn cooking_class(name: &str) -> bool {
    KINDS.iter().any(|(class, _)| *class == name)
}

impl Execution<'_> {
    pub(super) fn clone_choice(&mut self, choice: Value) -> Result<Value> {
        if choice == Value::Null {
            return Ok(choice);
        }
        let exact = self.vm.heap.class(choice)? == EXACT_CHOICE;
        let mut values = self.vm.heap.values(choice)?.to_vec();
        if exact {
            for value in &mut values {
                *value = self.item_value(self.item_data(*value)?.clone())?;
            }
        }
        self.allocate(
            if exact { EXACT_CHOICE } else { MATERIAL_CHOICE },
            Data::Values(values),
        )
    }

    pub(super) fn input_choice(&mut self, source: Value) -> Result<Value> {
        if source == Value::Null {
            return Err(illegal("input cannot be null"));
        }
        match self.vm.heap.class(source)? {
            MATERIAL_CHOICE | EXACT_CHOICE => self.clone_choice(source),
            _ => self.single_material(source),
        }
    }

    fn cooking_init(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let (key, rest) = if m.descriptor.starts_with("(Lorg/bukkit/NamespacedKey;") {
            (arg(args, 0)?, &args[1..])
        } else {
            let id = uuid::random_uuid().map_err(|e| illegal(e.to_string()))?;
            (
                self.key(&format!("bukkit:{}", uuid::uuid_to_string(id)))?,
                args,
            )
        };
        let [result, source, tail @ ..] = rest else {
            return Ok(None);
        };
        if key == Value::Null {
            return Err(illegal("key cannot be null"));
        }
        let output = self.item_data(*result)?;
        if output.is_empty() {
            return Err(illegal("Recipe cannot have an empty result"));
        }
        let result = self.item_value(output.clone())?;
        let input = if m.descriptor.contains("Lorg/bukkit/material/MaterialData;") {
            let material =
                self.virtual_call(*source, "getItemType", "()Lorg/bukkit/Material;", &[])?;
            self.single_material(material)?
        } else {
            self.input_choice(*source)?
        };
        self.put(this, "key", key)?;
        self.put(this, "result", result)?;
        self.put(this, "input", input)?;
        if m.class != STONECUTTING {
            let (experience, time) = match tail {
                [] | [Value::Int(_)] => (0.0, DEFAULT_COOKING_TIME),
                [Value::Float(experience)] => (*experience, DEFAULT_COOKING_TIME),
                [experience, time] | [_, experience, time] => (experience.float()?, time.int()?),
                _ => return Ok(None),
            };
            self.put(this, "experience", Value::Float(experience))?;
            self.put(this, "cookingTime", Value::Int(time))?;
        }
        Ok(Some(Value::Null))
    }

    pub(super) fn cooking_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" => return self.cooking_init(m, this, args),
            "getInput" => self.choice_stack(self.field(this, "input"))?,
            "getInputChoice" => self.clone_choice(self.field(this, "input"))?,
            "setInput" => {
                let input = self.single_material(first()?)?;
                self.put(this, "input", input)?;
                this
            }
            "setInputChoice" => {
                let input = self.input_choice(first()?)?;
                self.put(this, "input", input)?;
                this
            }
            "getExperience" => Value::Float(self.field(this, "experience").float()?),
            "setExperience" => {
                self.put(this, "experience", Value::Float(first()?.float()?))?;
                Value::Null
            }
            "getCookingTime" => Value::Int(self.field(this, "cookingTime").int()?),
            "setCookingTime" => {
                let time = first()?.int()?;
                if time < 0 {
                    return Err(illegal("cookingTime must be >= 0"));
                }
                self.put(this, "cookingTime", Value::Int(time))?;
                Value::Null
            }
            "getGroup" => match self.field(this, "group") {
                Value::Null => self.string("")?,
                group => group,
            },
            "setGroup" => {
                if first()? == Value::Null {
                    return Err(illegal("group cannot be null"));
                }
                self.put(this, "group", first()?)?;
                Value::Null
            }
            "getCategory" if m.class != STONECUTTING => match self.field(this, "category") {
                Value::Null => self.enum_value(CATEGORY, "MISC")?,
                category => category,
            },
            "setCategory" if m.class != STONECUTTING => {
                if first()? == Value::Null {
                    return Err(illegal("category cannot be null"));
                }
                self.put(this, "category", first()?)?;
                Value::Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn cooking_object(&mut self, name: &str, recipe: &CookingRecipe) -> Result<Value> {
        let class = KINDS
            .iter()
            .find(|(_, kind)| *kind == recipe.kind)
            .map_or(FURNACE, |(class, _)| *class);
        let object = self.station_object(class, name, &recipe.input, &recipe.result)?;
        self.put(object, "experience", Value::Float(recipe.experience))?;
        self.put(object, "cookingTime", Value::Int(recipe.time))?;
        Ok(object)
    }

    pub(super) fn stonecutting_object(
        &mut self,
        name: &str,
        recipe: &StonecutterRecipe,
    ) -> Result<Value> {
        self.station_object(STONECUTTING, name, &recipe.input, &recipe.result)
    }

    fn station_object(
        &mut self,
        class: &str,
        name: &str,
        input: &StationInput,
        result: &calcite_data::CraftedStack,
    ) -> Result<Value> {
        let object = self.new_object(class)?;
        let key = self.key(name)?;
        let result = self.crafted_value(result)?;
        let input = self.station_choice(input)?;
        self.put(object, "key", key)?;
        self.put(object, "result", result)?;
        self.put(object, "input", input)?;
        Ok(object)
    }

    pub(super) fn add_cooking(&mut self, recipe: Value) -> Result<Option<bool>> {
        let mut kind = None;
        for (class, cooking) in KINDS {
            if self.is_instance(recipe, class)? {
                kind = Some(cooking);
                break;
            }
        }
        let stonecutting = kind.is_none() && self.is_instance(recipe, STONECUTTING)?;
        if kind.is_none() && !stonecutting {
            return Ok(None);
        }
        let key = self.text(self.field(recipe, "key"))?.to_owned();
        let result = self.crafted_stack(self.field(recipe, "result"))?;
        let choice = self.field(recipe, "input");
        let input = self.station_input(choice)?;
        Ok(Some(match kind {
            Some(kind) => {
                let time = self.field(recipe, "cookingTime").int()?;
                let experience = self.field(recipe, "experience").float()?;
                RecipeData::add_cooking(&key, kind, input, result, time, experience)
            }
            None => RecipeData::add_stonecutting(&key, input, result),
        }))
    }
}
