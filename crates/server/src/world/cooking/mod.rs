mod furnace;

use crate::crash_report::{TICKING_BLOCK_ENTITY, crash};
use calcite_data::{CookingKind, CookingRecipe, CraftedStack, Direction, RecipeData, entry_id};
use calcite_items::{ItemStack, item_tag, validated_template};

use super::block_entities::type_name;
use super::Level;
use super::blocks::Pos;
use super::fuel::Resolvable;

const COOKING_FUEL: &str = "minecraft:cooking_fuel";
const ITEMS: &str = "minecraft:item";
const BUCKET: &str = "minecraft:bucket";
const FUEL_BOTTOM_TAKEABLE: &str = "minecraft:furnace_fuel_bottom_takeable";
const SLOTS_FOR_UP: [usize; 1] = [0];
const SLOTS_FOR_DOWN: [usize; 2] = [2, 1];
const SLOTS_FOR_SIDES: [usize; 1] = [1];
const FUEL_SLOT: usize = 1;
const RESULT_SLOT: usize = 2;
const NO_BURN_TIME: i32 = 0;
const NORMAL_SPEED: f32 = 1.0;

pub fn cooking_kind(block_entity: u16) -> Option<CookingKind> {
    match type_name(block_entity) {
        "minecraft:furnace" => Some(CookingKind::Smelting),
        "minecraft:blast_furnace" => Some(CookingKind::Blasting),
        "minecraft:smoker" => Some(CookingKind::Smoking),
        _ => None,
    }
}

pub fn item_id(name: &str) -> u32 {
    entry_id(ITEMS, name).expect("vanilla has this item")
}

pub fn is_bucket(stack: &ItemStack) -> bool {
    stack.item == item_id(BUCKET)
}

pub fn is_fuel(stack: &ItemStack) -> bool {
    stack.component(COOKING_FUEL).is_some()
}

pub fn furnace_slots_for_face(face: Direction) -> &'static [usize] {
    match face {
        Direction::Down => &SLOTS_FOR_DOWN,
        Direction::Up => &SLOTS_FOR_UP,
        _ => &SLOTS_FOR_SIDES,
    }
}

pub fn furnace_can_place(items: &[Option<ItemStack>], slot: usize, stack: &ItemStack) -> bool {
    match slot {
        RESULT_SLOT => false,
        FUEL_SLOT => is_fuel(stack) || is_bucket(stack) && !items[FUEL_SLOT].as_ref().is_some_and(is_bucket),
        _ => true,
    }
}

pub fn furnace_can_take_through_face(slot: usize, stack: &ItemStack, face: Direction) -> bool {
    face != Direction::Down || slot != FUEL_SLOT || item_tag(FUEL_BOTTOM_TAKEABLE).is_some_and(|items| items.contains(&stack.item))
}

pub fn cooking_recipe<'a>(data: &'a RecipeData, name: &str) -> Option<&'a CookingRecipe> {
    data.id_of(name).and_then(|id| data.cooking_recipe(id))
}

pub fn matches(recipe: &CookingRecipe, input: &ItemStack) -> bool {
    recipe.input.matches(input.item, input)
}

pub fn find_recipe<'a>(data: &'a RecipeData, kind: CookingKind, input: &ItemStack, hint: Option<&str>) -> Option<&'a CookingRecipe> {
    if let Some(hinted) = hint.and_then(|hint| cooking_recipe(data, hint)).filter(|recipe| recipe.kind == kind && matches(recipe, input)) {
        return Some(hinted);
    }
    data.cooking.iter().find(|recipe| recipe.kind == kind && matches(recipe, input))
}

pub fn crafted(result: &CraftedStack) -> ItemStack {
    ItemStack::from_wire_patch(result.item, result.count, &result.patch).expect("recipe results are valid patches")
}

pub fn created(result: &CraftedStack) -> Option<ItemStack> {
    validated(crafted(result), result.item, result.count, &result.patch)
}

pub fn validated(stack: ItemStack, item: u32, count: i32, patch: &[u8]) -> Option<ItemStack> {
    let template = ItemStack::wire_patch(patch).expect("recipe results are valid patches");
    validated_template(stack, item, count, &template)
}

pub fn result_of(recipe: &CookingRecipe) -> ItemStack {
    created(&recipe.result).unwrap_or_else(ItemStack::empty)
}

impl Level {
    fn burn_duration(&mut self, fuel: &ItemStack, pos: Pos) -> i32 {
        self.resolved_int(fuel, Resolvable { component: COOKING_FUEL, index: 0 }, |level| level.container_site(pos), NO_BURN_TIME).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }

    fn speed_multiplier(&mut self, fuel: &ItemStack, pos: Pos) -> f32 {
        self.resolved_float(fuel, Resolvable { component: COOKING_FUEL, index: 1 }, |level| level.container_site(pos), NORMAL_SPEED).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }
}

pub fn total_cook_time(recipe: &CookingRecipe, speed_multiplier: f32) -> i32 {
    if speed_multiplier > 0.0 {
        (recipe.time as f32 / speed_multiplier).ceil() as i32
    } else {
        recipe.time
    }
}
