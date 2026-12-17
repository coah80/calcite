use std::path::Path;

use calcite_data::attribute_id;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Accounter, Compound, Tag};

use calcite_data::identifier;
use crate::load_problems;
use crate::nbt_file::{FileError, read_nbt_file};

pub struct SavedPlayer {
    pub dimension: Option<String>,
    pub position: Option<[f64; 3]>,
    pub rotation: Option<[f32; 2]>,
    pub motion: Option<[f64; 3]>,
    pub on_ground: Option<bool>,
    pub fall_distance: Option<f64>,
    pub no_gravity: Option<bool>,
    pub game_type: Option<i32>,
    pub previous_game_type: Option<i32>,
    pub recipe_book: Option<SavedRecipeBook>,
    pub abilities: Option<SavedAbilities>,
    pub health: Option<f32>,
    pub absorption: Option<f32>,
    pub food_level: Option<i32>,
    pub saturation: Option<f32>,
    pub experience_progress: Option<f32>,
    pub experience_level: Option<i32>,
    pub experience_total: Option<i32>,
    pub score: Option<i32>,
    pub selected_slot: Option<i32>,
    pub problems: Vec<String>,
    pub attributes: Vec<SavedAttribute>,
    pub inventory: Vec<(u8, ItemStack)>,
    pub equipment: Vec<(EquipmentSlot, ItemStack)>,
    pub ender_items: Vec<(u8, ItemStack)>,
    pub fire: Option<i16>,
    pub air: Option<i32>,
    pub invulnerable: Option<bool>,
    pub portal_cooldown: Option<i32>,
    pub invulnerable_time: Option<i32>,
    pub ticks_frozen: Option<i32>,
    pub hurt_time: Option<i16>,
    pub death_time: Option<i16>,
    pub fall_flying: Option<bool>,
    pub impulse_grace: Option<i32>,
    pub sleep_timer: Option<i16>,
    pub xp_seed: Option<i32>,
    pub food_tick_timer: Option<i32>,
    pub exhaustion: Option<f32>,
    pub seen_credits: Option<bool>,
    pub spawn_extra_particles_on_fall: Option<bool>,
    pub warden: Option<SavedWardenTracker>,
    pub tags: Vec<String>,
    pub kept: Compound,
    pub attached: Compound,
    pub post_effects: Vec<String>,
}

#[derive(Clone, Copy, Default)]
pub struct SavedWardenTracker {
    pub ticks_since_last_warning: i32,
    pub warning_level: i32,
    pub cooldown_ticks: i32,
}

pub struct SavedAbilities {
    pub invulnerable: Option<bool>,
    pub flying: Option<bool>,
    pub may_fly: Option<bool>,
    pub instabuild: Option<bool>,
    pub may_build: Option<bool>,
    pub flying_speed: Option<f32>,
    pub walking_speed: Option<f32>,
}

pub struct SavedAttribute {
    pub attribute: usize,
    pub base: f64,
    pub modifiers: Vec<SavedModifier>,
}

pub struct SavedModifier {
    pub id: String,
    pub amount: f64,
    pub operation: u8,
}

pub struct SavedRecipeBook {
    pub settings: [bool; 8],
    pub recipes: Vec<String>,
    pub to_be_displayed: Vec<String>,
}

const ENTITY_TAGS: &str = "Tags";
pub const MAX_ENTITY_TAGS: usize = 1024;
const KEPT_FLAGS: [&str; 4] = ["CustomNameVisible", "Silent", "Glowing", "HasVisualFire"];
const ATTACHED_KEYS: [&str; 2] = ["ender_pearls", "RootVehicle"];
pub const PLUGIN_VALUES: &str = "BukkitValues";

pub const KEPT_KEYS: [&str; 22] = [
    PLUGIN_VALUES,
    "CustomName",
    "CustomNameVisible",
    "Silent",
    "Glowing",
    "HasVisualFire",
    "data",
    "current_explosion_impact_pos",
    "active_effects",
    "sleeping_pos",
    "last_hurt_by_player",
    "last_hurt_by_player_memory_time",
    "last_hurt_by_mob",
    "ticks_since_last_hurt_by_mob",
    "locator_bar_icon",
    "LastDeathLocation",
    "entered_nether_pos",
    "last_explosion_impact_pos",
    "respawn",
    "raid_omen_position",
    "ShoulderEntityLeft",
    "ShoulderEntityRight",
];
const MODIFIER_OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];
pub(crate) const RECIPE_BOOK_SETTINGS: [&str; 8] = [
    "isGuiOpen",
    "isFilteringCraftable",
    "isFurnaceGuiOpen",
    "isFurnaceFilteringCraftable",
    "isBlastingFurnaceGuiOpen",
    "isBlastingFurnaceFilteringCraftable",
    "isSmokerGuiOpen",
    "isSmokerFilteringCraftable",
];

impl SavedPlayer {
    pub fn load(path: &Path) -> Result<Option<SavedPlayer>, FileError> {
        Ok(read_nbt_file(path, Accounter::unlimited())?
            .map(|data| SavedPlayer::parse(&calcite_datafix::upgrade_player(data).into_java_order())))
    }

    fn parse(data: &Compound) -> SavedPlayer {
        let mut problems = Vec::new();
        load_problems::attributes(data, &mut problems);
        let inventory = load_problems::slotted_items(data, "Inventory", &mut problems);
        let ender_items = load_problems::slotted_items(data, "EnderItems", &mut problems);
        SavedPlayer {
            problems,
            dimension: data.string("Dimension").and_then(identifier::parse),
            position: numbers(data.list("Pos"), Tag::double_value),
            rotation: numbers(data.list("Rotation"), Tag::float_value),
            motion: numbers(data.list("Motion"), Tag::double_value),
            on_ground: data.boolean("OnGround"),
            fall_distance: data.get("fall_distance").and_then(Tag::double_value),
            no_gravity: data.boolean("NoGravity"),
            game_type: data.int("playerGameType"),
            previous_game_type: data.int("previousPlayerGameType"),
            recipe_book: data.compound("recipeBook").and_then(SavedRecipeBook::parse),
            abilities: data.compound("abilities").and_then(SavedAbilities::parse),
            health: data.float("Health"),
            absorption: data.float("AbsorptionAmount"),
            food_level: data.int("foodLevel"),
            saturation: data.float("foodSaturationLevel"),
            experience_progress: data.float("XpP"),
            experience_level: data.int("XpLevel"),
            experience_total: data.int("XpTotal"),
            score: data.int("Score"),
            selected_slot: data.int("SelectedItemSlot"),
            attributes: data
                .list("attributes")
                .unwrap_or_default()
                .iter()
                .filter_map(SavedAttribute::parse)
                .collect(),
            inventory,
            equipment: data
                .get("equipment")
                .map(ItemStack::decode_equipment)
                .unwrap_or_default(),
            ender_items,
            fire: short(data, "Fire"),
            air: data.int("Air"),
            invulnerable: data.boolean("Invulnerable"),
            portal_cooldown: data.int("PortalCooldown"),
            invulnerable_time: data.int("invulnerable_time"),
            ticks_frozen: data.int("TicksFrozen"),
            hurt_time: short(data, "HurtTime"),
            death_time: short(data, "DeathTime"),
            fall_flying: data.boolean("FallFlying"),
            impulse_grace: data.int("current_impulse_context_reset_grace_time"),
            sleep_timer: short(data, "SleepTimer"),
            xp_seed: data.int("XpSeed"),
            food_tick_timer: data.int("foodTickTimer"),
            exhaustion: data.float("foodExhaustionLevel"),
            seen_credits: data.boolean("seenCredits"),
            spawn_extra_particles_on_fall: data.boolean("spawn_extra_particles_on_fall"),
            warden: data.compound("warden_spawn_tracker").and_then(SavedWardenTracker::parse),
            tags: entity_tags(data),
            kept: kept(data),
            attached: attached(data),
            post_effects: post_effects(data),
        }
    }
}

fn short(data: &Compound, key: &str) -> Option<i16> {
    data.int(key).map(|value| value as i16)
}

fn entity_tags(data: &Compound) -> Vec<String> {
    let Some(Tag::List(tags)) = data.get(ENTITY_TAGS) else {
        return Vec::new();
    };
    if tags.len() > MAX_ENTITY_TAGS {
        return Vec::new();
    }
    tags.iter()
        .map(|tag| match tag {
            Tag::String(text) => Some(text.clone()),
            _ => None,
        })
        .collect::<Option<Vec<String>>>()
        .unwrap_or_default()
}

fn attached(data: &Compound) -> Compound {
    let mut attached = Compound::new();
    for key in ATTACHED_KEYS {
        if let Some(tag) = data.get(key) {
            attached.insert(key.to_owned(), tag.clone());
        }
    }
    attached
}

fn kept(data: &Compound) -> Compound {
    let mut kept = Compound::new();
    for key in KEPT_KEYS {
        let Some(tag) = data.get(key) else {
            continue;
        };
        let tag = if KEPT_FLAGS.contains(&key) {
            match data.boolean(key) {
                Some(true) => Tag::Byte(1),
                _ => continue,
            }
        } else {
            match tag {
                Tag::Compound(values) if values.is_empty() && matches!(key, "data" | PLUGIN_VALUES) => continue,
                _ => tag.clone(),
            }
        };
        kept.insert(key.to_owned(), tag);
    }
    kept
}

impl SavedWardenTracker {
    fn parse(data: &Compound) -> Option<SavedWardenTracker> {
        let field = |key: &str| match data.get(key) {
            None => Some(0),
            Some(tag) => tag.int_value().filter(|value| *value >= 0),
        };
        Some(SavedWardenTracker {
            ticks_since_last_warning: field("ticks_since_last_warning")?,
            warning_level: field("warning_level")?,
            cooldown_ticks: field("cooldown_ticks")?,
        })
    }
}

impl SavedAbilities {
    fn parse(data: &Compound) -> Option<SavedAbilities> {
        Some(SavedAbilities {
            invulnerable: optional(data, "invulnerable", Tag::byte_value)?.map(|value| value != 0),
            flying: optional(data, "flying", Tag::byte_value)?.map(|value| value != 0),
            may_fly: optional(data, "mayfly", Tag::byte_value)?.map(|value| value != 0),
            instabuild: optional(data, "instabuild", Tag::byte_value)?.map(|value| value != 0),
            may_build: optional(data, "mayBuild", Tag::byte_value)?.map(|value| value != 0),
            flying_speed: optional(data, "flySpeed", Tag::float_value)?,
            walking_speed: optional(data, "walkSpeed", Tag::float_value)?,
        })
    }
}

impl SavedAttribute {
    pub fn parse(tag: &Tag) -> Option<SavedAttribute> {
        let Tag::Compound(data) = tag else {
            return None;
        };
        let attribute = attribute_id(&identifier::parse(data.string("id")?)?)?;
        Some(SavedAttribute {
            attribute,
            base: optional(data, "base", Tag::double_value)?.unwrap_or(0.0),
            modifiers: data
                .list("modifiers")
                .unwrap_or_default()
                .iter()
                .filter_map(SavedModifier::parse)
                .collect(),
        })
    }
}

impl SavedModifier {
    fn parse(tag: &Tag) -> Option<SavedModifier> {
        let Tag::Compound(data) = tag else {
            return None;
        };
        let operation = data.string("operation")?;
        Some(SavedModifier {
            id: identifier::parse(data.string("id")?)?,
            amount: data.double("amount")?,
            operation: MODIFIER_OPERATIONS
                .iter()
                .position(|name| *name == operation)? as u8,
        })
    }
}

fn optional<T>(data: &Compound, key: &str, convert: fn(&Tag) -> Option<T>) -> Option<Option<T>> {
    match data.get(key) {
        None => Some(None),
        Some(tag) => convert(tag).map(Some),
    }
}

impl SavedRecipeBook {
    fn parse(data: &Compound) -> Option<SavedRecipeBook> {
        let ids = |key: &str| -> Option<Vec<String>> {
            let ids = data
                .list(key)?
                .iter()
                .filter_map(|tag| match tag {
                    Tag::String(id) => identifier::parse(id),
                    _ => None,
                })
                .collect();
            Some(ids)
        };
        Some(SavedRecipeBook {
            settings: RECIPE_BOOK_SETTINGS.map(|key| data.boolean(key).unwrap_or(false)),
            recipes: ids("recipes")?,
            to_be_displayed: ids("toBeDisplayed")?,
        })
    }
}

fn numbers<T: Copy + Default, const N: usize>(
    list: Option<&[Tag]>,
    convert: fn(&Tag) -> Option<T>,
) -> Option<[T; N]> {
    let list = list?;
    if list.len() != N {
        return None;
    }
    let mut values = [T::default(); N];
    for (value, tag) in values.iter_mut().zip(list) {
        *value = convert(tag)?;
    }
    Some(values)
}

fn post_effects(data: &Compound) -> Vec<String> {
    let Some(list) = data.list("post_effects") else {
        return Vec::new();
    };
    let ids: Option<Vec<String>> = list
        .iter()
        .map(|tag| match tag {
            Tag::String(id) => identifier::parse(id),
            _ => None,
        })
        .collect();
    ids.unwrap_or_default()
}
