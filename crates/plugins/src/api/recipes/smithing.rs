use super::super::location::illegal;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use calcite_data::{RecipeData, SmithingRecipe, SmithingResult, StationInput};
use calcite_nbt::Tag;

pub(in crate::api) const TRANSFORM: &str = "org/bukkit/inventory/SmithingTransformRecipe";
pub(in crate::api) const TRIM: &str = "org/bukkit/inventory/SmithingTrimRecipe";
pub(in crate::api) const SMITHING: &str = "org/bukkit/inventory/SmithingRecipe";
const PATTERN: &str = "org/bukkit/inventory/meta/trim/TrimPattern";
const PARTS: [&str; 3] = ["template", "base", "addition"];

pub(super) fn native(class: &str) -> bool {
    matches!(class, TRANSFORM | TRIM | SMITHING)
}

impl Execution<'_> {
    pub(super) fn smithing_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let result = match m.name {
            "<init>" => {
                let names: &[&str] = match m.class {
                    TRANSFORM => &["key", "result", "template", "base", "addition"],
                    TRIM => &["key", "template", "base", "addition"],
                    _ => &["key", "result", "base", "addition"],
                };
                if args.len() < names.len() {
                    return Ok(None);
                }
                let mut rest = &args[names.len()..];
                for (name, &value) in names.iter().zip(args) {
                    let value = match *name {
                        "key" if value == Value::Null => return Err(illegal("key cannot be null")),
                        "key" => value,
                        "result" => {
                            let stack = self.item_data(value)?;
                            if stack.is_empty() {
                                return Err(illegal("Recipe cannot have an empty result"));
                            }
                            self.item_value(stack.clone())?
                        }
                        _ if value == Value::Null => self.material_choice(&[])?,
                        _ => self.clone_choice(value)?,
                    };
                    self.put(this, name, value)?;
                }
                if m.class == TRIM {
                    let pattern = if let Some((&pattern, tail)) = rest.split_first()
                        && !matches!(pattern, Value::Int(_))
                    {
                        if pattern == Value::Null {
                            return Err(illegal("trim pattern cannot be null"));
                        }
                        rest = tail;
                        pattern
                    } else {
                        let template = self.choice_stack(self.field(this, "template"))?;
                        let pattern = if template == Value::Null {
                            None
                        } else {
                            self.item_data(template)?
                                .kind
                                .strip_suffix("_armor_trim_smithing_template")
                        };
                        self.registry_entry(
                            PATTERN,
                            &pattern.unwrap_or("minecraft:bolt").to_owned(),
                        )?
                    };
                    self.put(this, "trimPattern", pattern)?;
                }
                self.put(
                    this,
                    "copyDataComponents",
                    rest.first().copied().unwrap_or(true.into()),
                )?;
                Value::Null
            }
            "getKey" => self.field(this, "key"),
            "getTemplate" | "getBase" | "getAddition" => {
                self.clone_choice(self.field(this, &m.name[3..].to_ascii_lowercase()))?
            }
            "getTrimPattern" => self.field(this, "trimPattern"),
            "getResult" => {
                let result = self.field(this, "result");
                if result == Value::Null {
                    self.item_value(crate::Item::empty())?
                } else {
                    self.item_value(self.item_data(result)?.clone())?
                }
            }
            "willCopyDataComponents" | "willCopyNbt" => {
                self.field(this, "copyDataComponents").truth().into()
            }
            "setCopyDataComponents" | "setCopyNbt" => {
                self.put(this, "copyDataComponents", first()?)?;
                Value::Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn smithing_object(&mut self, name: &str, recipe: &SmithingRecipe) -> Result<Value> {
        let object = self.new_object(match recipe.result {
            SmithingResult::Transform(_) if recipe.template.is_none() => SMITHING,
            SmithingResult::Transform(_) => TRANSFORM,
            SmithingResult::Trim(_) => TRIM,
        })?;
        let key = self.key(name)?;
        self.put(object, "key", key)?;
        match &recipe.result {
            SmithingResult::Transform(stack) => {
                let result = self.crafted_value(stack)?;
                self.put(object, "result", result)?;
            }
            SmithingResult::Trim(Tag::String(pattern)) => {
                let pattern = self.registry_entry(PATTERN, pattern)?;
                self.put(object, "trimPattern", pattern)?;
            }
            SmithingResult::Trim(_) => {}
        }
        for (name, ingredient) in PARTS.into_iter().zip([
            recipe.template.as_ref(),
            Some(&recipe.base),
            recipe.addition.as_ref(),
        ]) {
            let choice = match ingredient {
                Some(input) => self.station_choice(input)?,
                None => self.material_choice(&[])?,
            };
            self.put(object, name, choice)?;
        }
        self.put(object, "copyDataComponents", recipe.copy_components.into())?;
        Ok(object)
    }

    pub(super) fn add_smithing(&mut self, recipe: Value) -> Result<Option<bool>> {
        if !self.is_instance(recipe, SMITHING)? {
            return Ok(None);
        }
        let transform = !self.is_instance(recipe, TRIM)?;
        let copy_components = self.field(recipe, "copyDataComponents").truth();
        let key = self.text(self.field(recipe, "key"))?.to_owned();
        let mut parts: [Option<StationInput>; 3] = Default::default();
        for (part, name) in parts.iter_mut().zip(PARTS) {
            let choice = self.field(recipe, name);
            if choice == Value::Null || self.vm.heap.values(choice)?.is_empty() {
                continue;
            }
            *part = Some(self.station_input(choice)?);
        }
        let [template, base, addition] = parts;
        let base = base.ok_or_else(|| illegal("smithing base cannot be null"))?;
        let result = if transform {
            SmithingResult::Transform(self.crafted_stack(self.field(recipe, "result"))?)
        } else {
            let pattern = self.field(recipe, "trimPattern");
            if pattern == Value::Null {
                return Err(illegal("trim pattern cannot be null"));
            }
            SmithingResult::Trim(Tag::String(
                self.text(self.field(pattern, "registryKey"))?.to_owned(),
            ))
        };
        Ok(Some(RecipeData::add_smithing(
            &key,
            template,
            base,
            addition,
            result,
            copy_components,
        )))
    }
}
