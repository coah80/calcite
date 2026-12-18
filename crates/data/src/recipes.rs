use std::any::Any;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, RwLock};

use crate::generated::{BANNER_COLORS, CRAFTING_REMAINDERS, DYE_DIFFUSE_COLORS, FIREWORK_COLORS};

pub type Ingredient = Arc<[u32]>;

pub type StackTest = Arc<dyn Fn(&dyn Any) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct RecipeDefinition {
    pub name: Arc<str>,
    pub special: bool,
    pub show_notification: bool,
    pub displays: Range<u32>,
}

#[derive(Clone)]
pub struct CraftedStack {
    pub item: u32,
    pub count: i32,
    pub patch: Box<[u8]>,
}

#[derive(Clone)]
pub enum CraftingRule {
    None,
    Repair,
    FireworkRocket {
        shell: Ingredient,
        fuel: Ingredient,
        star: Ingredient,
        result: CraftedStack,
    },
    FireworkStar {
        shapes: Box<[(u16, Ingredient)]>,
        trail: Ingredient,
        twinkle: Ingredient,
        fuel: Ingredient,
        dye: Ingredient,
        result: CraftedStack,
    },
    FireworkStarFade {
        target: Ingredient,
        dye: Ingredient,
        result: CraftedStack,
    },
    BookCloning {
        source: Ingredient,
        material: Ingredient,
        generations: (i32, i32),
        result: CraftedStack,
    },
    ShieldDecoration {
        banner: Ingredient,
        target: Ingredient,
        result: CraftedStack,
    },
    BannerDuplicate {
        banner: Ingredient,
        result: CraftedStack,
    },
    Imbue {
        source: Ingredient,
        material: Ingredient,
        result: CraftedStack,
    },
    DecoratedPot {
        sides: [Ingredient; 4],
        result: CraftedStack,
    },
    Shaped {
        width: usize,
        height: usize,
        slots: Box<[Option<Ingredient>]>,
        result: CraftedStack,
    },
    Shapeless {
        ingredients: Box<[Ingredient]>,
        result: CraftedStack,
    },
    Transmute {
        input: Ingredient,
        material: Ingredient,
        min: i32,
        max: i32,
        add_count: bool,
        item: Option<u32>,
        count: i32,
        patch: Box<[u8]>,
    },
    Dye {
        target: Ingredient,
        dye: Ingredient,
        result: CraftedStack,
    },
    MapExtending {
        map: Ingredient,
        material: Ingredient,
        item: Option<u32>,
        count: i32,
        patch: Box<[u8]>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookingKind {
    Smelting,
    Blasting,
    Smoking,
    Campfire,
}

#[derive(Clone)]
pub struct CookingRecipe {
    pub recipe: u16,
    pub kind: CookingKind,
    pub input: Ingredient,
    pub result: CraftedStack,
    pub time: i32,
    pub experience: f32,
}

#[derive(Clone)]
pub enum SmithingResult {
    Transform(CraftedStack),
    Trim(calcite_nbt::Tag),
}

#[derive(Clone)]
pub struct SmithingRecipe {
    pub recipe: u16,
    pub template: Option<Ingredient>,
    pub base: Ingredient,
    pub addition: Option<Ingredient>,
    pub result: SmithingResult,
}

#[derive(Clone)]
pub struct StonecutterRecipe {
    pub recipe: u16,
    pub input: Ingredient,
    pub result: CraftedStack,
}

#[derive(Clone)]
pub struct BrewingRecipe {
    pub recipe: u16,
    pub input: Ingredient,
    pub input_test: Option<StackTest>,
    pub reagent: Ingredient,
    pub reagent_test: Option<StackTest>,
    pub result: CraftedStack,
}

#[derive(Clone, Default)]
pub struct RecipeData {
    pub recipes: Vec<RecipeDefinition>,
    pub rules: Vec<CraftingRule>,
    pub cooking: Vec<CookingRecipe>,
    pub smithing: Vec<SmithingRecipe>,
    pub stonecutter: Vec<StonecutterRecipe>,
    pub brewing: Vec<BrewingRecipe>,
    pub property_sets: Vec<(&'static str, Box<[u32]>)>,
    pub display_bytes: Vec<u8>,
    pub display_offsets: Vec<u32>,
    pub display_ranges: Vec<(u32, u32)>,
    pub update_recipes: Vec<u8>,
    pub by_name: HashMap<Arc<str>, u16>,
}

impl RecipeData {
    pub fn add_crafting(name: &str, rule: CraftingRule) -> bool {
        match &rule {
            CraftingRule::Shapeless { ingredients, .. } if (1..=9).contains(&ingredients.len()) => {}
            CraftingRule::Shaped { width, height, slots, .. }
                if (1..=3).contains(width) && (1..=3).contains(height)
                    && slots.len() == width * height && slots.iter().any(Option::is_some) => {}
            _ => return false,
        }
        let mut lock = CURRENT.write().expect("the recipe data lock is never poisoned");
        let Some(current) = lock.as_mut() else { return false };
        if current.by_name.contains_key(name) {
            return false;
        }
        let data = Arc::make_mut(current);
        let index = data.recipes.iter().position(|r| r.name.is_empty()).unwrap_or(data.recipes.len());
        if index >= u16::MAX as usize { return false; }
        let name = Arc::<str>::from(name);
        let end = data.recipes.last().map_or(0, |r| r.displays.end);
        data.by_name.insert(name.clone(), index as u16);
        let definition = RecipeDefinition { name, special: true, show_notification: false, displays: end..end };
        if index == data.recipes.len() {
            data.recipes.push(definition);
            data.rules.push(rule);
        } else {
            data.recipes[index] = definition;
            data.rules[index] = rule;
        }
        true
    }

    pub fn remove_crafting(name: &str) -> bool {
        let mut lock = CURRENT.write().expect("the recipe data lock is never poisoned");
        let Some(current) = lock.as_mut() else { return false };
        let Some(id) = current.id_of(name) else { return false };
        if !current.recipe(id).special || !matches!(current.rule(id), CraftingRule::Shapeless { .. } | CraftingRule::Shaped { .. }) {
            return false;
        }
        let data = Arc::make_mut(current);
        data.by_name.remove(name);
        data.recipes[id as usize].name = Arc::from("");
        data.rules[id as usize] = CraftingRule::None;
        true
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    pub fn recipe(&self, id: u16) -> &RecipeDefinition {
        &self.recipes[usize::from(id)]
    }

    pub fn rule(&self, id: u16) -> &CraftingRule {
        &self.rules[usize::from(id)]
    }

    pub fn learnable(&self) -> impl Iterator<Item = u16> + '_ {
        (0..self.recipes.len() as u16).filter(|&id| !self.recipe(id).special)
    }

    pub fn property_set(&self, name: &str) -> &[u32] {
        self.property_sets.iter().find(|(key, _)| *key == name).map_or(&[], |(_, items)| items)
    }

    pub fn cooking_recipe(&self, id: u16) -> Option<&CookingRecipe> {
        let index = self.cooking.binary_search_by_key(&id, |cooking| cooking.recipe).ok()?;
        Some(&self.cooking[index])
    }

    pub fn smithing_recipe(&self, id: u16) -> Option<&SmithingRecipe> {
        let index = self.smithing.binary_search_by_key(&id, |smithing| smithing.recipe).ok()?;
        Some(&self.smithing[index])
    }

    pub fn stonecutter_recipe(&self, id: u16) -> Option<&StonecutterRecipe> {
        let index = self.stonecutter.binary_search_by_key(&id, |cutting| cutting.recipe).ok()?;
        Some(&self.stonecutter[index])
    }

    pub fn display_entry(&self, display: u32) -> &[u8] {
        let display = display as usize;
        &self.display_bytes[self.display_offsets[display] as usize..self.display_offsets[display + 1] as usize]
    }

    pub fn display(&self, display: u32) -> Option<&[u8]> {
        let (start, end) = *self.display_ranges.get(display as usize)?;
        Some(&self.display_bytes[start as usize..end as usize])
    }

    pub fn recipe_of_display(&self, display: u32) -> Option<u16> {
        let recipe = self.recipes.partition_point(|definition| definition.displays.end <= display);
        self.recipes.get(recipe).filter(|definition| definition.displays.contains(&display)).map(|_| recipe as u16)
    }

    pub fn smelted(&self, item: u32) -> Option<&CraftedStack> {
        self.cooking
            .iter()
            .find(|recipe| recipe.kind == CookingKind::Smelting && recipe.input.contains(&item))
            .map(|recipe| &recipe.result)
    }
}

static CURRENT: RwLock<Option<Arc<RecipeData>>> = RwLock::new(None);

pub fn recipes() -> Arc<RecipeData> {
    let current = CURRENT.read().expect("the recipe data lock is never poisoned");
    current.clone().unwrap_or_default()
}

pub fn install_recipes(data: RecipeData) {
    *CURRENT.write().expect("the recipe data lock is never poisoned") = Some(Arc::new(data));
}

pub fn crafting_remainder(item: u32) -> Option<(u32, i32)> {
    let index = CRAFTING_REMAINDERS.binary_search_by_key(&item, |(source, _, _)| *source).ok()?;
    let (_, remainder, count) = CRAFTING_REMAINDERS[index];
    Some((remainder, count))
}

pub fn dye_diffuse_color(dye: usize) -> i32 {
    DYE_DIFFUSE_COLORS[dye]
}

pub fn firework_color(dye: usize) -> i32 {
    FIREWORK_COLORS[dye]
}

pub fn banner_color(item: u32) -> Option<u16> {
    let index = BANNER_COLORS.binary_search_by_key(&item, |(banner, _)| *banner).ok()?;
    Some(BANNER_COLORS[index].1)
}
