use std::fs;
use std::io::{self, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use calcite_data::attributes;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Oversized, Tag, write_named};

use crate::level_data::DATA_VERSION;
use crate::player_data::{RECIPE_BOOK_SETTINGS, SavedAttribute, SavedWardenTracker};

const MODIFIER_OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

pub struct SnapshotAbilities {
    pub invulnerable: bool,
    pub flying: bool,
    pub may_fly: bool,
    pub instabuild: bool,
    pub may_build: bool,
    pub flying_speed: f32,
    pub walking_speed: f32,
}

pub struct SnapshotRecipeBook {
    pub settings: [bool; 8],
    pub recipes: Vec<String>,
    pub to_be_displayed: Vec<String>,
}

pub struct PlayerSnapshot<'a> {
    pub uuid: u128,
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub rotation: [f32; 2],
    pub fall_distance: f64,
    pub fire: i32,
    pub air: i32,
    pub on_ground: bool,
    pub invulnerable: bool,
    pub portal_cooldown: i32,
    pub invulnerable_time: i32,
    pub no_gravity: bool,
    pub ticks_frozen: i32,
    pub health: f32,
    pub hurt_time: i32,
    pub death_time: i32,
    pub absorption: f32,
    pub impulse_grace: i32,
    pub attributes: Vec<SavedAttribute>,
    pub fall_flying: bool,
    pub equipment: Vec<(EquipmentSlot, &'a ItemStack)>,
    pub inventory: Vec<(u8, &'a ItemStack)>,
    pub selected_slot: i32,
    pub sleep_timer: i32,
    pub sleeping_pos: Option<[i32; 3]>,
    pub experience_progress: f32,
    pub experience_level: i32,
    pub experience_total: i32,
    pub xp_seed: i32,
    pub score: i32,
    pub food_level: i32,
    pub food_tick_timer: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub abilities: SnapshotAbilities,
    pub ender_items: Vec<(u8, &'a ItemStack)>,
    pub warden: SavedWardenTracker,
    pub game_type: i32,
    pub previous_game_type: Option<i32>,
    pub seen_credits: bool,
    pub recipe_book: SnapshotRecipeBook,
    pub dimension: &'a str,
    pub spawn_extra_particles_on_fall: bool,
    pub tags: Vec<&'a str>,
    pub kept: &'a Compound,
    pub combat: Compound,
    pub root_vehicle: Option<&'a Compound>,
    pub ender_pearls: &'a [Compound],
    pub post_effects: &'a [String],
}

struct Builder<'a> {
    compound: Compound,
    kept: &'a Compound,
    combat: &'a Compound,
    wants: &'a dyn Fn(&str) -> bool,
}

impl Builder<'_> {
    fn put(&mut self, key: &str, tag: impl FnOnce() -> Tag) {
        if (self.wants)(key) {
            self.compound.insert(key.to_owned(), tag());
        }
    }

    fn keep(&mut self, keys: &[&str]) {
        for key in keys {
            if (self.wants)(key)
                && let Some(tag) = self.kept.get(key).or_else(|| self.combat.get(key))
            {
                self.compound.insert((*key).to_owned(), tag.clone());
            }
        }
    }
}

fn boolean(value: bool) -> Tag {
    Tag::Byte(i8::from(value))
}

fn doubles(values: &[f64]) -> Tag {
    Tag::List(values.iter().map(|value| Tag::Double(*value)).collect())
}

fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut compound = Compound::new();
    for (key, tag) in entries {
        compound.insert(key.to_owned(), tag);
    }
    Tag::Compound(compound)
}

fn slotted(items: &[(u8, &ItemStack)]) -> Tag {
    Tag::List(
        items
            .iter()
            .map(|(slot, stack)| ItemStack::encode_slotted(*slot, stack))
            .collect(),
    )
}

pub fn attribute_tag(saved: &SavedAttribute) -> Tag {
    let mut entries = vec![
        ("id", Tag::String(attributes()[saved.attribute].name.to_owned())),
        ("base", Tag::Double(saved.base)),
    ];
    if !saved.modifiers.is_empty() {
        let modifiers = saved
            .modifiers
            .iter()
            .map(|modifier| {
                compound(vec![
                    ("id", Tag::String(modifier.id.clone())),
                    ("amount", Tag::Double(modifier.amount)),
                    (
                        "operation",
                        Tag::String(MODIFIER_OPERATIONS[usize::from(modifier.operation)].to_owned()),
                    ),
                ])
            })
            .collect();
        entries.push(("modifiers", Tag::List(modifiers)));
    }
    compound(entries)
}

fn strings(values: &[&str]) -> Tag {
    Tag::List(values.iter().map(|value| Tag::String((*value).to_owned())).collect())
}

fn owned_strings(values: &[String]) -> Tag {
    Tag::List(values.iter().map(|value| Tag::String(value.clone())).collect())
}

impl PlayerSnapshot<'_> {
    pub fn to_nbt(&self) -> Compound {
        self.to_nbt_with(&|_| true)
    }

    pub fn to_nbt_with(&self, wants: &dyn Fn(&str) -> bool) -> Compound {
        let mut out = Builder {
            compound: Compound::new(),
            kept: self.kept,
            combat: &self.combat,
            wants,
        };
        out.put("Pos", || doubles(&self.position));
        out.put("Motion", || doubles(&self.motion));
        out.put("Rotation", || Tag::List(self.rotation.iter().map(|value| Tag::Float(*value)).collect()));
        out.put("fall_distance", || Tag::Double(self.fall_distance));
        out.put("Fire", || Tag::Short(self.fire as i16));
        out.put("Air", || Tag::Short(self.air as i16));
        out.put("OnGround", || boolean(self.on_ground));
        out.put("Invulnerable", || boolean(self.invulnerable));
        out.put("PortalCooldown", || Tag::Int(self.portal_cooldown));
        if self.invulnerable_time > 0 {
            out.put("invulnerable_time", || Tag::Int(self.invulnerable_time));
        }
        out.put("UUID", || Tag::from_uuid(self.uuid));
        out.keep(&["CustomName", "CustomNameVisible", "Silent"]);
        if self.no_gravity {
            out.put("NoGravity", || boolean(true));
        }
        out.keep(&["Glowing"]);
        if self.ticks_frozen > 0 {
            out.put("TicksFrozen", || Tag::Int(self.ticks_frozen));
        }
        out.keep(&["HasVisualFire"]);
        if !self.tags.is_empty() {
            out.put("Tags", || strings(&self.tags));
        }
        out.keep(&["data", crate::PLUGIN_VALUES]);
        out.put("Health", || Tag::Float(self.health));
        out.put("HurtTime", || Tag::Short(self.hurt_time as i16));
        out.put("DeathTime", || Tag::Short(self.death_time as i16));
        out.put("AbsorptionAmount", || Tag::Float(self.absorption));
        out.put("current_impulse_context_reset_grace_time", || Tag::Int(self.impulse_grace));
        out.keep(&["current_explosion_impact_pos"]);
        out.put("attributes", || Tag::List(self.attributes.iter().map(attribute_tag).collect()));
        out.keep(&["active_effects"]);
        out.put("FallFlying", || boolean(self.fall_flying));
        if let Some(pos) = self.sleeping_pos {
            out.put("sleeping_pos", || Tag::IntArray(pos.to_vec()));
        }
        out.put("Brain", || compound(vec![("memories", compound(Vec::new()))]));
        out.keep(&[
            "last_hurt_by_player",
            "last_hurt_by_player_memory_time",
            "last_hurt_by_mob",
            "ticks_since_last_hurt_by_mob",
        ]);
        let holds_selected = self.inventory.iter().any(|(slot, _)| i32::from(*slot) == self.selected_slot);
        if !self.equipment.is_empty() || holds_selected {
            out.put("equipment", || ItemStack::encode_equipment(&self.equipment));
        }
        out.keep(&["locator_bar_icon"]);
        out.put("DataVersion", || Tag::Int(DATA_VERSION));
        out.put("Inventory", || slotted(&self.inventory));
        out.put("SelectedItemSlot", || Tag::Int(self.selected_slot));
        out.put("SleepTimer", || Tag::Short(self.sleep_timer as i16));
        out.put("XpP", || Tag::Float(self.experience_progress));
        out.put("XpLevel", || Tag::Int(self.experience_level));
        out.put("XpTotal", || Tag::Int(self.experience_total));
        out.put("XpSeed", || Tag::Int(self.xp_seed));
        out.put("Score", || Tag::Int(self.score));
        out.put("foodLevel", || Tag::Int(self.food_level));
        out.put("foodTickTimer", || Tag::Int(self.food_tick_timer));
        out.put("foodSaturationLevel", || Tag::Float(self.saturation));
        out.put("foodExhaustionLevel", || Tag::Float(self.exhaustion));
        let abilities = &self.abilities;
        out.put(
            "abilities",
            || compound(vec![
                ("invulnerable", boolean(abilities.invulnerable)),
                ("flying", boolean(abilities.flying)),
                ("mayfly", boolean(abilities.may_fly)),
                ("instabuild", boolean(abilities.instabuild)),
                ("mayBuild", boolean(abilities.may_build)),
                ("flySpeed", Tag::Float(abilities.flying_speed)),
                ("walkSpeed", Tag::Float(abilities.walking_speed)),
            ]),
        );
        out.put("EnderItems", || slotted(&self.ender_items));
        out.keep(&["LastDeathLocation"]);
        out.put(
            "warden_spawn_tracker",
            || compound(vec![
                ("ticks_since_last_warning", Tag::Int(self.warden.ticks_since_last_warning)),
                ("warning_level", Tag::Int(self.warden.warning_level)),
                ("cooldown_ticks", Tag::Int(self.warden.cooldown_ticks)),
            ]),
        );
        out.put("playerGameType", || Tag::Int(self.game_type));
        if let Some(previous) = self.previous_game_type {
            out.put("previousPlayerGameType", || Tag::Int(previous));
        }
        out.put("seenCredits", || boolean(self.seen_credits));
        out.keep(&["entered_nether_pos", "last_explosion_impact_pos"]);
        if let Some(root_vehicle) = self.root_vehicle {
            out.put("RootVehicle", || Tag::Compound(root_vehicle.clone()));
        }
        out.put("recipeBook", || self.recipe_book_nbt());
        out.put("Dimension", || Tag::String(self.dimension.to_owned()));
        out.keep(&["respawn"]);
        out.put("spawn_extra_particles_on_fall", || boolean(self.spawn_extra_particles_on_fall));
        out.keep(&["raid_omen_position"]);
        if !self.ender_pearls.is_empty() {
            out.put("ender_pearls", || Tag::List(self.ender_pearls.iter().cloned().map(Tag::Compound).collect()));
        }
        out.put("post_effects", || Tag::List(self.post_effects.iter().map(|id| Tag::String(id.clone())).collect()));
        out.keep(&["ShoulderEntityLeft", "ShoulderEntityRight"]);
        out.compound.into_java_order()
    }

    fn recipe_book_nbt(&self) -> Tag {
        let book = &self.recipe_book;
        let mut entries: Vec<(&str, Tag)> = RECIPE_BOOK_SETTINGS
            .iter()
            .zip(book.settings)
            .filter(|(_, set)| *set)
            .map(|(key, _)| (*key, boolean(true)))
            .collect();
        entries.push(("recipes", owned_strings(&book.recipes)));
        entries.push(("toBeDisplayed", owned_strings(&book.to_be_displayed)));
        compound(entries)
    }
}

pub fn save_player(world: &Path, uuid: &str, player: &PlayerSnapshot) -> io::Result<Vec<Oversized>> {
    let dir = world.join("players/data");
    fs::create_dir_all(&dir)?;
    let mut raw = Vec::new();
    let oversized = write_named(&player.to_nbt(), &mut raw);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    let temp = dir.join(format!("{uuid}-saving.dat"));
    fs::write(&temp, encoder.finish()?)?;
    owner_only(&temp)?;
    let target = dir.join(format!("{uuid}.dat"));
    if target.exists() {
        let backup = dir.join(format!("{uuid}.dat_old"));
        if backup.exists() {
            fs::remove_file(&backup)?;
        }
        fs::rename(&target, &backup)?;
    }
    fs::rename(&temp, &target)?;
    Ok(oversized)
}

#[cfg(unix)]
fn owner_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn owner_only(_path: &Path) -> io::Result<()> {
    Ok(())
}
