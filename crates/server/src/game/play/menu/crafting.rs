use crate::outbox::Outbox;
use calcite_data::game_rule_ids::LIMITED_CRAFTING;
use calcite_items::ItemStack;
use calcite_protocol::play;


use super::super::recipe_book::RecipeBook;
use super::super::{CREATIVE, PlayListener};
use super::layout::{CRAFT_START, Kind, RESULT_SLOT};
use super::sync::next_state;
use super::{Acting, Menu, encoded};
use crate::crafting::{self, Family, Placement};
use crate::world::maps::post_process;
use crate::game::{Shared, send};

const CRAFTED: &str = "minecraft:crafted";

fn recipe_allowed(recipe: u16, recipe_book: &RecipeBook, shared: &Shared) -> bool {
    crafting::is_special(recipe)
        || !shared.world.rules.boolean(LIMITED_CRAFTING)
        || recipe_book.contains(&calcite_data::recipes().recipe(recipe).name)
}

fn recompute(menu: &mut Menu, recipe_book: &RecipeBook, shared: &Shared, commands: &Outbox, hint: Option<u16>) {
    let size = menu.kind.grid_size();
    let grid = crafting::grid(&menu.contents.craft, size, size);
    let found = if grid.is_empty() {
        None
    } else {
        let mut maps = shared.world.maps.lock();
        hint.filter(|&hint| crafting::recipe_matches(hint, &grid, &mut *maps))
            .or_else(|| crafting::find(&grid, &mut *maps))
    };
    let mut result = None;
    menu.contents.recipe_used = None;
    menu.contents.recipe_set = None;
    if let Some(recipe) = found
        && recipe_allowed(recipe, recipe_book, shared)
    {
        menu.contents.recipe_used = Some(recipe);
        menu.contents.recipe_set = Some(calcite_data::recipes());
        result = crafting::assemble(recipe, &grid);
    }
    let packet = encoded(result.as_ref());
    menu.force_remote(RESULT_SLOT, result.as_ref());
    menu.contents.result = result;
    menu.contents.prepare = shared.world.levels.first().is_some_and(|level| level.plugin_events.smp.prepare);
    let state = next_state(&mut menu.state_id);
    send(commands, play::container_set_slot(menu.id, state, RESULT_SLOT as i16, &packet));
}

pub(super) fn used_items(stacks: &[Option<ItemStack>]) -> Vec<ItemStack> {
    stacks.iter().map(|stack| stack.clone().unwrap_or_else(ItemStack::empty)).collect()
}

impl PlayListener {
    pub(in crate::game) fn plugin_crafting_menu(&self) -> (i32, usize) {
        let menu = self.menus.open.as_ref().filter(|m| m.kind.crafts()).unwrap_or(&self.menus.inventory);
        (menu.id, menu.contents.craft.len())
    }

    pub(in crate::game) fn plugin_crafting_item(&self, id: i32, index: usize) -> Option<Option<&ItemStack>> {
        let menu = if id == super::INVENTORY_MENU { &self.menus.inventory } else {
            self.menus.open.as_ref().filter(|m| m.id == id && m.kind.crafts())?
        };
        if index == RESULT_SLOT { return Some(menu.contents.result.as_ref()); }
        Some(menu.contents.craft.get(index - CRAFT_START)?.as_ref())
    }

    pub(in crate::game) fn edit_crafting(&mut self, id: i32, change: calcite_plugins::CraftingEdit, commands: &Outbox, shared: &Shared) -> bool {
        let menu = if id == super::INVENTORY_MENU { &mut self.menus.inventory } else {
            let Some(menu) = self.menus.open.as_mut().filter(|m| m.id == id && m.kind.crafts()) else { return false };
            menu
        };
        match change {
            calcite_plugins::CraftingEdit::Matrix(mut values) => {
                if values.len() > menu.contents.craft.len() { return false; }
                values.resize_with(menu.contents.craft.len(), || None);
                menu.contents.craft = values;
            }
            calcite_plugins::CraftingEdit::Slot(RESULT_SLOT, stack) => {
                menu.contents.result = stack;
                return true;
            }
            calcite_plugins::CraftingEdit::Slot(index, stack) => {
                let Some(slot) = menu.contents.craft.get_mut(index - CRAFT_START) else { return false };
                *slot = stack;
            }
        }
        recompute(menu, &self.recipe_book, shared, commands, None);
        true
    }

    pub fn crafting_changed(&mut self, commands: &Outbox, shared: &Shared) {
        recompute(&mut self.menus.inventory, &self.recipe_book, shared, commands, None);
    }

    pub(super) fn grid_changed(&mut self, acting: &mut Acting) {
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        if matches!(menu.kind, Kind::Crafting(_)) && menu.contents.placing {
            return;
        }
        recompute(menu, &self.recipe_book, acting.shared, acting.commands, None);
    }

    pub(super) fn finish_recipe_placement(&mut self, recipe: u16, placement: &Placement, acting: &mut Acting) -> Result<(), String> {
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        menu.contents.placing = false;
        if !matches!(menu.kind, Kind::Crafting(_)) {
            return Ok(());
        }
        if placement.family != Family::Crafting {
            return Err(super::placing::cast_failure("CraftingInput", crafting::recipe_input_class(&calcite_data::recipes(), recipe)));
        }
        recompute(menu, &self.recipe_book, acting.shared, acting.commands, Some(recipe));
        Ok(())
    }

    pub(super) fn quick_crafted(&mut self, original: &ItemStack, count: i32, acting: &mut Acting) {
        self.menus.active_mut().contents.remove_count += count;
        self.check_take_achievements(&mut original.clone(), acting);
    }

    fn check_take_achievements(&mut self, stack: &mut ItemStack, acting: &mut Acting) {
        let count = self.menus.active().contents.remove_count;
        if count > 0 {
            let item = calcite_data::registry("minecraft:item")
                .and_then(|items| items.name_of(stack.item as usize))
                .expect("crafted items are registered");
            self.award_named_stat(CRAFTED, item, count, acting.commands, acting.scores);
            post_process(stack, &mut acting.shared.world.maps.lock());
        }
        if let Some(recipe) = self.menus.active().contents.recipe_used
            && self.award_used_recipe(recipe, acting)
        {
            self.menus.active_mut().contents.recipe_used = None;
        }
        self.menus.active_mut().contents.remove_count = 0;
    }

    pub(super) fn recipe_crafted(&mut self, recipe: &str, used: &[ItemStack], acting: &mut Acting) {
        let board = &*acting.scores.board;
        let mut announcements = Vec::new();
        self.trigger_recipe_crafted(acting.commands, acting.shared, board, (recipe, used), &mut announcements);
        acting.others.extend(announcements);
    }

    pub(super) fn award_used_recipe(&mut self, recipe: u16, acting: &mut Acting) -> bool {
        let used = used_items(&self.menus.active().contents.craft);
        let current = calcite_data::recipes();
        let held = self.menus.active().contents.recipe_set.clone().unwrap_or_else(|| current.clone());
        let definition = held.recipe(recipe);
        let (name, special) = (definition.name.clone(), definition.special);
        self.recipe_crafted(&name, &used, acting);
        if special {
            return false;
        }
        let board = &*acting.scores.board;
        let mut announcements = Vec::new();
        match current.id_of(&name) {
            Some(recipe) => {
                self.award_recipes(acting.commands, acting.shared, board, &[recipe], &mut announcements);
            }
            None => self.learn_dropped_recipe(acting.commands, acting.shared, board, &name, &mut announcements),
        }
        acting.others.extend(announcements);
        true
    }

    pub(super) fn craft_in_slot(&mut self, index: usize, stack: &mut ItemStack, acting: &mut Acting) {
        post_process(stack, &mut acting.shared.world.maps.lock());
        if let Some(source) = self.menu_item_mut(acting, index) {
            *source = stack.clone();
        }
    }

    pub(super) fn take_result(&mut self, taken: &mut ItemStack, acting: &mut Acting) {
        self.check_take_achievements(taken, acting);
        let size = self.menus.active().kind.grid_size();
        let menu = self.menus.active();
        let grid = crafting::grid(&menu.contents.craft, size, size);
        let (width, height, left, top) = (grid.width, grid.height, grid.left, grid.top);
        let remaining = crafting::remaining(&grid, &mut *acting.shared.world.maps.lock());
        for y in 0..height {
            for x in 0..width {
                let index = CRAFT_START + x + left + (y + top) * size;
                if self.menu_item(acting, index).is_some() {
                    self.remove(index, 1, acting);
                }
                let replacement = match &remaining {
                    Some(remaining) => remaining[x + y * width].clone(),
                    None => self.menu_item(acting, index).cloned(),
                };
                let Some(mut replacement) = replacement else {
                    continue;
                };
                match self.menu_item(acting, index) {
                    None => self.set_slot_contents(index, Some(replacement), acting),
                    Some(existing) if existing.same_item_same_components(&replacement) => {
                        replacement.count += existing.count;
                        self.set_slot_contents(index, Some(replacement), acting);
                    }
                    Some(_) => {
                        let infinite = self.game_mode == CREATIVE;
                        if !self.inventory.add(&mut replacement, infinite) {
                            self.drop_stack(replacement, false, true, acting);
                        }
                    }
                }
            }
        }
    }
}
