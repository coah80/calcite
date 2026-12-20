use calcite_data::recipes;
use calcite_items::ItemStack;

use super::super::super::PlayListener;
use super::super::Acting;
use crate::world::cooking::created;

const NOT_SELECTED: i32 = -1;
const TAKE_RESULT: &str = "minecraft:ui.stonecutter.take_result";

pub(super) fn accepts(stack: &ItemStack) -> bool {
    recipes().stonecutter.iter().any(|recipe| recipe.input.matches(stack.item, stack))
}

fn recipes_for(stack: Option<&ItemStack>) -> Vec<usize> {
    let Some(stack) = stack else {
        return Vec::new();
    };
    recipes()
        .stonecutter
        .iter()
        .enumerate()
        .filter(|(_, recipe)| recipe.input.items.contains(&stack.item))
        .map(|(index, _)| index)
        .collect()
}

impl PlayListener {
    pub(super) fn stonecutter_changed(&mut self) {
        let input = self.input(0).cloned();
        let item = input.as_ref().map(|stack| stack.item);
        if item == self.state().input_item {
            let selected = self.state().selected;
            if selected != NOT_SELECTED { self.setup_cut(selected); }
            return;
        }
        self.state().input_item = item;
        self.state().selected = NOT_SELECTED;
        self.set_product(None);
        self.state().choices = recipes_for(input.as_ref());
        self.menus.active_mut().contents.recipe_set = Some(recipes());
    }

    fn setup_cut(&mut self, index: i32) {
        let choices = &self.menus.active().contents.station.choices;
        let chosen = usize::try_from(index).ok().and_then(|index| choices.get(index)).copied();
        match chosen {
            Some(choice) => {
                let data = self.menus.active().contents.recipe_set.clone().unwrap_or_else(recipes);
                let recipe = &data.stonecutter[choice];
                let matches = self.input(0).is_some_and(|stack| recipe.input.matches(stack.item, stack));
                self.state().recipe = matches.then_some(recipe.recipe);
                self.set_product(if matches { created(&recipe.result) } else { None });
            }
            None => {
                self.set_product(None);
                self.state().recipe = None;
            }
        }
    }

    pub(super) fn select_cut(&mut self, button: i32, acting: &mut Acting) -> bool {
        if self.state().selected == button {
            return false;
        }
        let valid = usize::try_from(button).is_ok_and(|index| index < self.menus.active().contents.station.choices.len());
        if valid {
            self.state().selected = button;
            self.setup_cut(button);
            self.broadcast_open_menu(acting);
        }
        true
    }

    pub(super) fn take_cut(&mut self, taken: &ItemStack, acting: &mut Acting) {
        let Some((pos, _)) = self.station() else {
            return;
        };
        self.award_crafted(taken, taken.count, acting);
        if let Some(recipe) = self.state().recipe
            && self.award_used_recipe(recipe, acting)
        {
            self.state().recipe = None;
        }
        let remaining = self.remove(0, 1, acting);
        if remaining.is_some() {
            let selected = self.state().selected;
            self.setup_cut(selected);
            self.broadcast_open_menu(acting);
        }
        self.station_sound(pos, TAKE_RESULT, true, acting);
    }
}
