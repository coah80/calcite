use calcite_data::{RecipeData, recipes};
use calcite_items::{ItemStack, Patch};
use calcite_protocol::play;

use super::super::inventory::usable_for_crafting;
use super::super::{CREATIVE, PlayListener, SPECTATOR};
use super::Acting;
use super::layout::{CRAFT_START, Kind};
use crate::crafting::{self, Family, Placement};
use crate::game::send;
use crate::game::stacked::Stacked;
use crate::world::cooking::matches;

const MAIN_SLOTS: usize = 36;
const FURNACE_INPUT: usize = 0;
const FURNACE_RESULT: usize = 2;
const FURNACE_SLOTS: usize = 3;
const RECIPE_PACKAGE: &str = "net.minecraft.world.item.crafting";

enum Placed {
    Nothing,
    Ghost,
}

struct Board {
    size: usize,
    inputs: Vec<usize>,
    clear: Vec<usize>,
    accounted: Vec<usize>,
    simple: bool,
}

fn board(kind: Kind) -> Option<Board> {
    match kind {
        Kind::Inventory | Kind::Crafting(_) => {
            let size = kind.grid_size();
            let grid: Vec<usize> = (CRAFT_START..CRAFT_START + size * size).collect();
            Some(Board {
                size,
                inputs: grid.clone(),
                clear: grid.clone(),
                accounted: grid,
                simple: true,
            })
        }
        Kind::Furnace { .. } => Some(Board {
            size: 1,
            inputs: vec![FURNACE_INPUT],
            clear: vec![FURNACE_INPUT, FURNACE_RESULT],
            accounted: (0..FURNACE_SLOTS).collect(),
            simple: false,
        }),
        _ => None,
    }
}

fn menu_family(kind: Kind) -> (Family, &'static str) {
    match kind {
        Kind::Furnace { .. } => (Family::Cooking, "AbstractCookingRecipe"),
        _ => (Family::Crafting, "CraftingRecipe"),
    }
}

pub(super) fn cast_failure(from: &str, to: &str) -> String {
    format!(
        "java.lang.ClassCastException: class {RECIPE_PACKAGE}.{from} cannot be cast to class {RECIPE_PACKAGE}.{to} ({RECIPE_PACKAGE}.{from} and {RECIPE_PACKAGE}.{to} are in unnamed module of loader 'app')"
    )
}

fn recipe_matches_cast(data: &RecipeData, kind: Kind, recipe: u16, placement: &Placement) -> Result<(), String> {
    let (family, class) = menu_family(kind);
    if placement.family == family {
        return Ok(());
    }
    Err(cast_failure(crafting::recipe_class(data, recipe), class))
}

fn account(available: &mut Stacked, stack: &ItemStack, simple: bool) {
    if !simple || usable_for_crafting(stack) {
        available.account(stack.item, stack.count.min(stack.max_stack_size()));
    }
}

fn item_max_stack_size(item: u32) -> i32 {
    ItemStack::new(item, 1, Patch::default()).max_stack_size()
}

fn positions(placement: &Placement, size: usize) -> Vec<(Option<usize>, usize)> {
    let (recipe_width, recipe_height) = placement.shape.unwrap_or((size, size));
    let half = size as f32 / 2.0;
    let mut entries = placement.slots.iter().peekable();
    let mut placed = Vec::new();
    let mut grid_index = 0;
    let mut y = 0;
    while y < size {
        let start_row = (half - recipe_height as f32 / 2.0).floor() as i64;
        if (recipe_height as f32) < half && start_row > y as i64 {
            grid_index += size;
            y += 1;
        }
        let start_column = (half - recipe_width as f32 / 2.0).floor() as i64;
        let centered = (recipe_width as f32) < half;
        for x in 0..size {
            if entries.peek().is_none() {
                return placed;
            }
            let (total, add) = if centered {
                let start = start_column as usize;
                (start + recipe_width, start <= x && x < start + recipe_width)
            } else {
                (recipe_width, x < recipe_width)
            };
            if add {
                let entry = entries.next().expect("checked above");
                placed.push((*entry, grid_index));
            } else if total == x {
                grid_index += size - x;
                break;
            }
            grid_index += 1;
        }
        y += 1;
    }
    placed
}

impl PlayListener {
    pub(super) fn place_recipe(&mut self, container: i32, display: i32, use_max_items: bool, now: u64, acting: &mut Acting) {
        self.last_action = now;
        let menu = self.menus.active();
        if self.game_mode == SPECTATOR || container != menu.id || !self.menu_still_valid(acting.shared) {
            return;
        }
        let (id, kind) = (menu.id, menu.kind);
        let Some(board) = board(kind) else {
            return;
        };
        let Some(display) = u32::try_from(display).ok() else {
            return;
        };
        let data = recipes();
        let Some(recipe) = data.recipe_of_display(display) else {
            return;
        };
        if !self.recipe_book.contains(&data.recipe(recipe).name) {
            return;
        }
        let Some(placement) = crafting::placement_info(&data, recipe) else {
            return;
        };
        let creative = self.game_mode == CREATIVE;
        self.menus.active_mut().contents.placing = kind.crafts();
        let placed = self.handle_placement((recipe, kind), &board, &placement, use_max_items, creative, acting);
        let finished = if kind.crafts() { self.finish_recipe_placement(recipe, &placement, acting) } else { Ok(()) };
        match finished.and(placed) {
            Err(problem) => self.fail_packet(
                &format!("ServerboundPlaceRecipePacket[containerId={container}, recipe=RecipeDisplayId[index={display}], useMaxItems={use_max_items}]"),
                &problem,
            ),
            Ok(Placed::Ghost) => {
                let bytes = data.display(display).expect("display ids come from the recipe table");
                send(acting.commands, play::place_ghost_recipe(id, bytes));
            }
            Ok(Placed::Nothing) => {}
        }
    }

    fn handle_placement(
        &mut self,
        (recipe, kind): (u16, Kind),
        board: &Board,
        placement: &Placement,
        use_max_items: bool,
        allow_dropping: bool,
        acting: &mut Acting,
    ) -> Result<Placed, String> {
        if !allow_dropping && !self.test_clear_grid(board, acting) {
            return Ok(Placed::Nothing);
        }
        let mut available = Stacked::new();
        for slot in 0..MAIN_SLOTS {
            if let Some(stack) = self.inventory.get(slot) {
                account(&mut available, stack, true);
            }
        }
        for &index in &board.accounted {
            if let Some(stack) = self.menu_item(acting, index) {
                account(&mut available, stack, board.simple);
            }
        }
        if available.try_pick(&placement.ingredients, 1, None) {
            recipe_matches_cast(&recipes(), kind, recipe, placement)?;
            self.place(recipe, board, placement, &mut available, use_max_items, acting);
            Ok(Placed::Nothing)
        } else {
            self.clear_grid(board, acting);
            Ok(Placed::Ghost)
        }
    }

    fn recipe_placed(&self, recipe: u16, acting: &Acting) -> bool {
        let menu = self.menus.active();
        match menu.kind {
            Kind::Furnace { .. } => {
                let input = self.menu_item(acting, FURNACE_INPUT);
                recipes().cooking_recipe(recipe).zip(input).is_some_and(|(cooking, input)| matches(cooking, input))
            }
            kind => {
                let size = kind.grid_size();
                crafting::recipe_matches(recipe, &crafting::grid(&menu.contents.craft, size, size), &mut *acting.shared.world.maps.lock())
            }
        }
    }

    fn place(
        &mut self,
        recipe: u16,
        board: &Board,
        placement: &Placement,
        available: &mut Stacked,
        use_max_items: bool,
        acting: &mut Acting,
    ) {
        let placed = self.recipe_placed(recipe, acting);
        let biggest = available.try_pick_all(&placement.ingredients, i32::MAX, None);
        let stacks: Vec<ItemStack> = board.inputs.iter().filter_map(|&index| self.menu_item(acting, index).cloned()).collect();
        if placed && stacks.iter().any(|stack| biggest.min(stack.max_stack_size()) < stack.count + 1) {
            return;
        }
        let amount = if use_max_items {
            biggest
        } else if placed {
            stacks.iter().map(|stack| stack.count).min().map_or(i32::MAX, |smallest| smallest + 1)
        } else {
            1
        };
        let mut used = Vec::new();
        if !available.try_pick(&placement.ingredients, amount, Some(&mut used)) {
            return;
        }
        let adjusted = used.iter().fold(amount, |value, &item| value.min(item_max_stack_size(item)));
        if adjusted != amount {
            used.clear();
            if !available.try_pick(&placement.ingredients, adjusted, Some(&mut used)) {
                return;
            }
        }
        self.clear_grid(board, acting);
        for (ingredient, grid_index) in positions(placement, board.size) {
            let Some(ingredient) = ingredient else {
                continue;
            };
            let mut remaining = adjusted;
            while remaining > 0 {
                remaining = self.move_item_to_grid(board.inputs[grid_index], used[ingredient], remaining, acting);
            }
        }
    }

    fn move_item_to_grid(&mut self, index: usize, item: u32, count: i32, acting: &mut Acting) -> i32 {
        let existing = self.menu_item(acting, index).cloned();
        let Some(slot) = self.inventory.find_crafting_ingredient(item, existing.as_ref()) else {
            return -1;
        };
        let available = self.inventory.get(slot).map_or(0, |stack| stack.count);
        let taken = if count < available {
            self.inventory.get_mut(slot).expect("the slot was found").split(count)
        } else {
            let whole = self.inventory.get(slot).cloned().expect("the slot was found");
            self.inventory.set(slot, None);
            whole
        };
        let taken_count = taken.count;
        match existing {
            None => self.set_slot_contents(index, Some(taken), acting),
            Some(_) => {
                if let Some(stack) = self.menu_item_mut(acting, index) {
                    stack.count += taken_count;
                }
            }
        }
        count - taken_count
    }

    fn test_clear_grid(&self, board: &Board, acting: &Acting) -> bool {
        let free_slots = (0..MAIN_SLOTS).filter(|&slot| self.inventory.get(slot).is_none()).count();
        let mut free: Vec<ItemStack> = Vec::new();
        let stacks: Vec<&ItemStack> = board.inputs.iter().filter_map(|&index| self.menu_item(acting, index)).collect();
        for stack in stacks {
            let mut copy = stack.clone();
            let room = self.inventory.slot_with_room(&copy);
            if room.is_none() && free.len() <= free_slots {
                for listed in &mut free {
                    let max = listed.max_stack_size();
                    if listed.item == copy.item && listed.count != max && listed.count + copy.count <= max {
                        listed.count += copy.count;
                        copy.count = 0;
                        break;
                    }
                }
                if copy.count > 0 {
                    if free.len() >= free_slots {
                        return false;
                    }
                    free.push(copy);
                }
            } else if room.is_none() {
                return false;
            }
        }
        true
    }

    fn clear_grid(&mut self, board: &Board, acting: &mut Acting) {
        let infinite = self.game_mode == CREATIVE;
        for &index in &board.clear {
            let mut left = None;
            if let Some(mut copy) = self.menu_item(acting, index).cloned() {
                self.inventory.place_back(&mut copy, infinite);
                if !copy.is_empty() {
                    self.drop_stack(copy.clone(), false, false, acting);
                    left = Some(copy);
                }
            }
            self.set_slot_contents(index, left, acting);
        }
        if self.menus.active().kind.crafts() {
            let contents = &mut self.menus.active_mut().contents;
            contents.result = None;
            contents.craft.fill(None);
        } else {
            for &index in &board.clear {
                self.put_menu_item(index, None, acting);
            }
        }
    }
}
