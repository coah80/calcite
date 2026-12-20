use calcite_data::{RecipeData, SmithingRecipe, SmithingResult, StationInput, recipes};
use calcite_items::{ItemStack, Value, decode_trim_pattern};

use super::super::super::PlayListener;
use super::super::Acting;
use crate::crafting::with_original;

const PROPERTY_SETS: [&str; 3] = ["minecraft:smithing_template", "minecraft:smithing_base", "minecraft:smithing_addition"];
const TRIM: &str = "minecraft:trim";
const PROVIDES_TRIM_MATERIAL: &str = "minecraft:provides_trim_material";
const SMITHING_USED: i32 = 1044;

pub(super) fn may_place(slot: usize, stack: &ItemStack) -> bool {
    PROPERTY_SETS
        .get(slot)
        .is_some_and(|set| recipes().property_set(set).binary_search(&stack.item).is_ok())
}

fn tests(ingredient: &StationInput, stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|stack| ingredient.matches(stack.item, stack))
}

fn tests_optional(ingredient: Option<&StationInput>, stack: Option<&ItemStack>) -> bool {
    match ingredient {
        Some(ingredient) => tests(ingredient, stack),
        None => stack.is_none(),
    }
}

fn find<'a>(data: &'a RecipeData, inputs: &[Option<ItemStack>]) -> Option<&'a SmithingRecipe> {
    data.smithing.iter().find(|recipe| {
        tests_optional(recipe.template.as_ref(), inputs[0].as_ref())
            && tests(&recipe.base, inputs[1].as_ref())
            && tests_optional(recipe.addition.as_ref(), inputs[2].as_ref())
    })
}

fn assemble(recipe: &SmithingRecipe, inputs: &[Option<ItemStack>]) -> Option<ItemStack> {
    let base = inputs[1].as_ref()?;
    match &recipe.result {
        SmithingResult::Transform(result) if recipe.copy_components => with_original(result, base, 0),
        SmithingResult::Transform(result) => crate::world::cooking::created(result),
        SmithingResult::Trim(pattern) => {
            let material = inputs[2].as_ref()?.component(PROVIDES_TRIM_MATERIAL)?.clone();
            let pattern = decode_trim_pattern(pattern).into_result().ok()?;
            let trim = Value::Record(vec![material, pattern]);
            if base.component(TRIM) == Some(&trim) {
                return None;
            }
            let mut trimmed = if recipe.copy_components { base.copy_with_count(1) } else { ItemStack::new(base.item, 1, Default::default()) };
            trimmed.set_component(TRIM, trim);
            Some(trimmed)
        }
    }
}

impl PlayListener {
    pub(super) fn smithing_changed(&mut self) {
        let contents = &self.menus.active().contents;
        let data = recipes();
        let found = find(&data, &contents.craft);
        let result = found.and_then(|recipe| assemble(recipe, &contents.craft));
        self.state().recipe = found.map(|recipe| recipe.recipe);
        self.menus.active_mut().contents.recipe_set = Some(data.clone());
        let missing = result.is_none();
        self.set_product(result);
        let full = self.menus.active().contents.craft.iter().all(Option::is_some);
        self.state().recipe_error = i32::from(full && missing);
    }

    pub(in super::super) fn refresh_smithing_error(&mut self) {
        let full = self.menus.active().contents.craft.iter().all(Option::is_some);
        let missing = self.menus.active().contents.result.is_none();
        self.state().recipe_error = i32::from(full && missing);
    }

    pub(super) fn smithing_accepts(&self, stack: &ItemStack) -> bool {
        (0..3).any(|slot| may_place(slot, stack) && self.input(slot).is_none())
    }

    pub(super) fn take_smithed(&mut self, taken: &ItemStack, acting: &mut Acting) {
        let Some((pos, _)) = self.station() else {
            return;
        };
        self.award_crafted(taken, taken.count, acting);
        if let Some(recipe) = self.state().recipe
            && self.award_used_recipe(recipe, acting)
        {
            self.state().recipe = None;
        }
        for slot in 0..3 {
            if let Some(mut stack) = self.input(slot).cloned() {
                stack.count -= 1;
                self.set_input(slot, Some(stack), acting);
            }
        }
        self.station_event(pos, SMITHING_USED, acting);
    }
}
