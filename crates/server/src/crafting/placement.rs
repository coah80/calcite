use calcite_data::{CookingKind, CraftingRule, Ingredient, RecipeData, SmithingResult};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Crafting,
    Cooking,
    Other,
}

pub struct Placement {
    pub ingredients: Vec<Ingredient>,
    pub slots: Vec<Option<usize>>,
    pub shape: Option<(usize, usize)>,
    pub family: Family,
}

fn listed(ingredients: Vec<Ingredient>, family: Family) -> Placement {
    Placement {
        slots: (0..ingredients.len()).map(Some).collect(),
        ingredients,
        shape: None,
        family,
    }
}

pub fn placement_info(data: &RecipeData, id: u16) -> Option<Placement> {
    placement(data, id).filter(|placement| !placement.slots.is_empty() && placement.ingredients.iter().all(|ingredient| !ingredient.is_empty()))
}

fn placement(data: &RecipeData, id: u16) -> Option<Placement> {
    if let Some(cooking) = data.cooking_recipe(id) {
        return Some(listed(vec![cooking.input.items.clone()], Family::Cooking));
    }
    if let Some(cutting) = data.stonecutter_recipe(id) {
        return Some(listed(vec![cutting.input.items.clone()], Family::Other));
    }
    if let Some(smithing) = data.smithing_recipe(id) {
        let parts = [smithing.template.as_ref(), Some(&smithing.base), smithing.addition.as_ref()];
        let mut ingredients = Vec::new();
        let slots = parts
            .into_iter()
            .map(|part| {
                part.map(|ingredient| {
                    ingredients.push(ingredient.items.clone());
                    ingredients.len() - 1
                })
            })
            .collect();
        return Some(Placement { ingredients, slots, shape: None, family: Family::Other });
    }
    crafting_placement(data.rule(id))
}

fn crafting_placement(rule: &CraftingRule) -> Option<Placement> {
    let all = |ingredients: Vec<Ingredient>| listed(ingredients, Family::Crafting);
    match rule {
        CraftingRule::Shaped {
            width, height, slots, ..
        } => {
            let mut ingredients = Vec::new();
            let slots = slots
                .iter()
                .map(|slot| {
                    slot.as_ref().map(|ingredient| {
                        ingredients.push(ingredient.clone());
                        ingredients.len() - 1
                    })
                })
                .collect();
            Some(Placement {
                ingredients,
                slots,
                shape: Some((*width, *height)),
                family: Family::Crafting,
            })
        }
        CraftingRule::Shapeless { ingredients, .. } => Some(all(ingredients.to_vec())),
        CraftingRule::Transmute { input, material, max, .. } => {
            let mut ingredients = vec![input.clone()];
            ingredients.extend(std::iter::repeat_n(material.clone(), *max as usize));
            Some(all(ingredients))
        }
        CraftingRule::Dye { target, dye, .. } => Some(all(vec![target.clone(), dye.clone()])),
        CraftingRule::Imbue { source, material, .. } => {
            let mut ingredients = vec![material.clone(); 9];
            ingredients[4] = source.clone();
            Some(all(ingredients))
        }
        _ => None,
    }
}

pub fn recipe_class(data: &RecipeData, id: u16) -> &'static str {
    if let Some(cooking) = data.cooking_recipe(id) {
        return match cooking.kind {
            CookingKind::Smelting => "SmeltingRecipe",
            CookingKind::Blasting => "BlastingRecipe",
            CookingKind::Smoking => "SmokingRecipe",
            CookingKind::Campfire => "CampfireCookingRecipe",
        };
    }
    if data.stonecutter_recipe(id).is_some() {
        return "StonecutterRecipe";
    }
    if let Some(smithing) = data.smithing_recipe(id) {
        return match smithing.result {
            SmithingResult::Transform(_) => "SmithingTransformRecipe",
            SmithingResult::Trim(_) => "SmithingTrimRecipe",
        };
    }
    match data.rule(id) {
        CraftingRule::Shaped { .. } => "ShapedRecipe",
        CraftingRule::Shapeless { .. } => "ShapelessRecipe",
        CraftingRule::Transmute { .. } => "TransmuteRecipe",
        CraftingRule::Dye { .. } => "DyeRecipe",
        CraftingRule::Imbue { .. } => "ImbueRecipe",
        _ => "CustomRecipe",
    }
}

pub fn recipe_input_class(data: &RecipeData, id: u16) -> &'static str {
    if data.smithing_recipe(id).is_some() {
        return "SmithingRecipeInput";
    }
    if data.cooking_recipe(id).is_some() || data.stonecutter_recipe(id).is_some() {
        return "SingleRecipeInput";
    }
    "CraftingInput"
}
