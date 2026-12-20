use std::sync::Arc;

use calcite_data::{
    BrewingRecipe, CookingRecipe, CraftingRule, RecipeData, RecipeDefinition, SmithingRecipe, StonecutterRecipe, entry_id,
};
use calcite_protocol::write_varint;

use crate::display::{self, Slot, holder_set};
use crate::recipe::{Decoded, Station};

const PROPERTY_SETS: [&str; 9] = [
    "minecraft:smithing_base",
    "minecraft:smithing_template",
    "minecraft:smithing_addition",
    "minecraft:furnace_input",
    "minecraft:blast_furnace_input",
    "minecraft:smoker_input",
    "minecraft:campfire_input",
    "minecraft:brewing_input",
    "minecraft:brewing_reagent",
];

pub struct Finalized {
    pub data: RecipeData,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Displays {
    groups: Vec<String>,
    bytes: Vec<u8>,
    offsets: Vec<u32>,
    ranges: Vec<(u32, u32)>,
}

impl Displays {
    fn group(&mut self, group: &str) -> i32 {
        if group.is_empty() {
            return 0;
        }
        let index = self.groups.iter().position(|known| known == group).unwrap_or_else(|| {
            self.groups.push(group.to_owned());
            self.groups.len() - 1
        });
        index as i32 + 1
    }

    fn add(&mut self, recipe: &Decoded, placeable: bool) -> std::ops::Range<u32> {
        let group = self.group(&recipe.group);
        let category = entry_id("minecraft:recipe_book_category", recipe.category).expect("recipe book categories are vanilla's") as i32;
        let first = self.ranges.len() as u32;
        for shown in &recipe.displays {
            write_varint(&mut self.bytes, self.ranges.len() as i32);
            let start = self.bytes.len() as u32;
            display::display(&mut self.bytes, shown);
            self.ranges.push((start, self.bytes.len() as u32));
            write_varint(&mut self.bytes, group);
            write_varint(&mut self.bytes, category);
            self.bytes.push(1);
            let requirements = if placeable { &recipe.requirements[..] } else { &[] };
            write_varint(&mut self.bytes, requirements.len() as i32);
            for requirement in requirements {
                holder_set(&mut self.bytes, requirement);
            }
            self.offsets.push(self.bytes.len() as u32);
        }
        first..self.ranges.len() as u32
    }
}

fn placeable(recipe: &Decoded) -> bool {
    recipe.special || (!recipe.requirements.is_empty() && recipe.requirements.iter().all(|source| !source.items.is_empty()))
}

fn property_set(recipes: &[(String, Decoded)], key: &str) -> Vec<u32> {
    let mut items: Vec<u32> = Vec::new();
    for (_, recipe) in recipes.iter().filter(|(_, recipe)| placeable(recipe)) {
        for (_, source) in recipe.properties.iter().filter(|(name, _)| *name == key) {
            for &item in source.items.iter() {
                if !items.contains(&item) {
                    items.push(item);
                }
            }
        }
    }
    items
}

pub fn finalize(recipes: Vec<(String, Decoded)>) -> Finalized {
    let mut data = RecipeData::default();
    let mut warnings = Vec::new();
    let mut displays = Displays { offsets: vec![0], ..Displays::default() };
    let sets: Vec<(&'static str, Vec<u32>)> = PROPERTY_SETS.iter().map(|key| (*key, property_set(&recipes, key))).collect();
    for (index, (name, recipe)) in recipes.into_iter().enumerate() {
        let id = index as u16;
        let name: Arc<str> = Arc::from(name.as_str());
        let placeable = placeable(&recipe);
        if !placeable {
            warnings.push(format!("Recipe {name} can't be placed due to empty ingredients and will be ignored"));
        }
        let range = displays.add(&recipe, placeable);
        data.by_name.insert(name.clone(), id);
        data.recipes.push(RecipeDefinition { name, special: recipe.special, show_notification: recipe.show_notification, displays: range });
        if let Station::Stonecutting { input, result } = &recipe.station
            && placeable
        {
            let mut entry = Vec::new();
            holder_set(&mut entry, input);
            display::slot(&mut entry, &Slot::Stack(result.clone()));
            data.stonecutter.push(StonecutterRecipe { recipe: id, input: input.items.clone().into(), result: result.clone(), entry: entry.into() });
        }
        let rule = station_parts(&mut data, id, recipe.station);
        data.rules.push(rule);
    }
    data.base_property_sets = sets
        .into_iter()
        .map(|(key, mut items)| {
            items.sort_unstable();
            (key, items.into_boxed_slice())
        })
        .collect();
    data.sync();
    data.display_bytes = displays.bytes;
    data.display_offsets = displays.offsets;
    data.display_ranges = displays.ranges;
    Finalized { data, warnings }
}

fn station_parts(data: &mut RecipeData, recipe: u16, station: Station) -> CraftingRule {
    match station {
        Station::Crafting(rule) => return rule,
        Station::Cooking { kind, input, result, time, experience } => data.cooking.push(CookingRecipe { recipe, kind, input: input.into(), result, time, experience }),
        Station::Smithing { template, base, addition, result } => data.smithing.push(SmithingRecipe {
            recipe, template: template.map(Into::into), base: base.into(), addition: addition.map(Into::into), result, copy_components: true,
        }),
        Station::Brewing { input, input_test, reagent, reagent_test, result } => {
            data.brewing.push(BrewingRecipe { recipe, input, input_test, reagent, reagent_test, result })
        }
        Station::Stonecutting { .. } => {}
    }
    CraftingRule::None
}
