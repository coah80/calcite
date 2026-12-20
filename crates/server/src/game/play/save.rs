use crate::outbox::Outbox;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_java::JavaHashSet;
use calcite_java::uuid::uuid_to_string;
use calcite_nbt::{Compound, Tag};
use calcite_world::{MAX_ENTITY_TAGS, PlayerSnapshot, SavedPlayer, SnapshotRecipeBook, Spawn, advancements_path, save_player};


use super::PlayListener;
use super::scores::Scores;
use super::stats::Custom;
use crate::game::Shared;
use crate::log;
use crate::nbt_strings;
use crate::world::respawn::RespawnConfig;

const ENDER_CHEST_SLOTS: usize = 27;
const CONTAINER_MAX_STACK_SIZE: i32 = 99;
const RESPAWN: &str = "respawn";
const FORCED: &str = "forced";
const SELECTED_ITEM: &str = "SelectedItem";
const RAID_OMEN_POSITION: &str = "raid_omen_position";
const RESPAWN_KEPT: [&str; 6] = [
    calcite_world::PLUGIN_VALUES,
    "entered_nether_pos",
    "last_explosion_impact_pos",
    "locator_bar_icon",
    "ShoulderEntityLeft",
    "ShoulderEntityRight",
];

pub struct Carried {
    invulnerable: bool,
    xp_seed: i32,
    seen_credits: bool,
    spawn_extra_particles_on_fall: bool,
    previous_game_type: Option<i32>,
    ender_items: Vec<Option<ItemStack>>,
    tags: JavaHashSet<String>,
    kept: Compound,
    post_effects: Vec<String>,
    post_effects_dirty: bool,
}

impl Carried {
    pub fn load(saved: Option<&SavedPlayer>, previous_game_type: Option<i32>, random: &mut calcite_random::LegacyRandom) -> Carried {
        let mut ender_items = vec![None; ENDER_CHEST_SLOTS];
        let Some(saved) = saved else {
            return Carried {
                invulnerable: false,
                xp_seed: 0,
                seen_credits: false,
                spawn_extra_particles_on_fall: false,
                previous_game_type,
                ender_items,
                tags: JavaHashSet::default(),
                kept: Compound::new(),
                post_effects: Vec::new(),
                post_effects_dirty: true,
            };
        };
        for (slot, stack) in &saved.ender_items {
            if let Some(target) = ender_items.get_mut(usize::from(*slot)) {
                *target = Some(stack.clone());
            }
        }
        let mut tags = JavaHashSet::default();
        for tag in &saved.tags {
            tags.insert(tag.clone());
        }
        Carried {
            invulnerable: saved.invulnerable.unwrap_or(false),
            xp_seed: saved
                .xp_seed
                .filter(|seed| *seed != 0)
                .unwrap_or_else(|| calcite_random::RandomSource::next_int(random)),
            seen_credits: saved.seen_credits.unwrap_or(false),
            spawn_extra_particles_on_fall: saved.spawn_extra_particles_on_fall.unwrap_or(false),
            previous_game_type,
            ender_items,
            tags,
            kept: super::kept_keys::clean(saved.kept.clone()),
            post_effects: saved.post_effects.clone(),
            post_effects_dirty: true,
        }
    }
}

impl Carried {
    pub fn xp_seed(&self) -> i32 {
        self.xp_seed
    }

    pub fn set_xp_seed(&mut self, seed: i32) {
        self.xp_seed = seed;
    }

    pub fn ender_item(&self, slot: usize) -> Option<&ItemStack> {
        self.ender_items[slot].as_ref()
    }

    pub fn ender_items(&self) -> &[Option<ItemStack>] {
        &self.ender_items
    }

    pub fn ender_item_mut(&mut self, slot: usize) -> Option<&mut ItemStack> {
        self.ender_items.get_mut(slot)?.as_mut()
    }

    pub fn set_ender_item(&mut self, slot: usize, stack: Option<ItemStack>) {
        self.ender_items[slot] = stack.filter(|stack| stack.count > 0).map(|mut stack| {
            stack.count = stack.count.min(stack.max_stack_size().min(CONTAINER_MAX_STACK_SIZE));
            stack
        });
    }

    pub(super) fn clear_respawn(&mut self){
        self.kept.remove(RESPAWN);
    }

    pub fn set_respawn(&mut self, spawn: &Spawn, forced: bool) {
        let mut respawn = spawn.to_nbt();
        if forced {
            respawn.insert(FORCED.to_owned(), Tag::Byte(1));
        }
        self.kept.insert(RESPAWN.to_owned(), Tag::Compound(respawn));
    }

    pub fn respawned(&self, keep_respawn: bool) -> Carried {
        let mut kept = Compound::new();
        let copied = RESPAWN_KEPT.iter().copied().chain(keep_respawn.then_some(RESPAWN));
        for key in copied {
            if let Some(tag) = self.kept.get(key) {
                kept.insert(key.to_owned(), tag.clone());
            }
        }
        let mut tags = JavaHashSet::default();
        for tag in self.tags.iter() {
            tags.insert(tag.clone());
        }
        Carried {
            invulnerable: false,
            xp_seed: self.xp_seed,
            seen_credits: self.seen_credits,
            spawn_extra_particles_on_fall: false,
            previous_game_type: self.previous_game_type,
            ender_items: self.ender_items.clone(),
            tags,
            kept,
            post_effects: self.post_effects.clone(),
            post_effects_dirty: true,
        }
    }

    pub fn raid_omen_position(&self) -> Option<[i32; 3]> {
        match self.kept.get(RAID_OMEN_POSITION) {
            Some(Tag::IntArray(parts)) if parts.len() == 3 => Some([parts[0], parts[1], parts[2]]),
            _ => None,
        }
    }

    pub fn set_raid_omen_position(&mut self, block: [i32; 3]) {
        self.kept.insert(RAID_OMEN_POSITION.to_owned(), Tag::IntArray(block.to_vec()));
    }

    pub fn clear_raid_omen_position(&mut self) {
        self.kept.remove(RAID_OMEN_POSITION);
    }

    pub fn respawn_config(&self) -> Option<RespawnConfig> {
        saved_respawn(&self.kept)
    }

    pub fn seen_credits(&self) -> bool {
        self.seen_credits
    }

    pub fn post_effects(&self) -> &[String] {
        &self.post_effects
    }

    pub fn add_post_effect(&mut self, id: &str) -> bool {
        if self.post_effects.iter().any(|known| known == id) {
            return false;
        }
        self.post_effects.push(id.to_owned());
        self.post_effects_dirty = true;
        true
    }

    pub fn clear_post_effects(&mut self) -> bool {
        if self.post_effects.is_empty() {
            return false;
        }
        self.post_effects.clear();
        self.post_effects_dirty = true;
        true
    }

    pub fn remove_post_effect(&mut self, id: &str) -> bool {
        let Some(index) = self.post_effects.iter().position(|known| known == id) else {
            return false;
        };
        self.post_effects.remove(index);
        self.post_effects_dirty = true;
        true
    }

    pub fn post_effects_packet(&mut self) -> Vec<u8> {
        self.post_effects_dirty = false;
        calcite_protocol::play::post_effects(&self.post_effects)
    }

    pub fn dirty_post_effects_packet(&mut self) -> Option<Vec<u8>> {
        self.post_effects_dirty.then(|| self.post_effects_packet())
    }

    pub fn mark_credits_seen(&mut self) {
        self.seen_credits = true;
    }

    pub fn previous_game_type(&self) -> Option<i32> {
        self.previous_game_type
    }

    pub fn invulnerable(&self) -> bool {
        self.invulnerable
    }

    pub fn kept(&self) -> &Compound {
        &self.kept
    }

    pub fn kept_mut(&mut self) -> &mut Compound {
        &mut self.kept
    }

    pub fn set_previous_game_type(&mut self, game_type: u8) {
        self.previous_game_type = Some(i32::from(game_type));
    }

    pub fn entity_tags(&self) -> Vec<&str> {
        self.tags.iter().map(String::as_str).collect()
    }

    pub fn matches_tag(&self, tag: &str) -> bool {
        if tag.is_empty() { self.tags.is_empty() } else { self.tags.contains(tag) }
    }

    pub fn add_tag(&mut self, tag: &str) -> bool {
        self.tags.len() < MAX_ENTITY_TAGS && self.tags.insert(tag.to_owned())
    }

    pub fn remove_tag(&mut self, tag: &str) -> bool {
        let removed = self.tags.remove(tag);
        if removed {
            crate::game::entities::tag_index::note_tag_loss(tag);
        }
        removed
    }
}

#[derive(Default)]
pub struct Attached {
    pub vehicle_spot: Option<[f64; 2]>,
    pub root_vehicle: Option<Compound>,
    pub ender_pearls: Vec<Compound>,
}

impl PlayListener {
    pub fn set_respawn(&mut self, spawn: &Spawn, forced: bool) {
        self.carried.set_respawn(spawn, forced);
    }

    pub fn leave(&mut self, shared: &Shared, attached: &Attached, commands: &Outbox, scores: &mut Scores) {
        self.award_stat(Custom::LeaveGame, 1, commands, scores);
        self.save(shared, attached);
    }

    pub fn save(&self, shared: &Shared, attached: &Attached) {
        if !self.persistent { return; }
        let uuid = uuid_to_string(self.profile.id);
        let world = &shared.world;
        match save_player(&world.dir, &uuid, &self.snapshot(shared, attached, &|_| true)) {
            Ok(oversized) => nbt_strings::report(&oversized),
            Err(_) => log::warn(&format!("Failed to save player data for {}", self.profile.name)),
        }
        self.stats.save();
        self.advancements.save(&advancements_path(&world.dir, &uuid));
    }

    pub fn entity_data(&self, shared: &Shared, attached: &Attached, wants: &dyn Fn(&str) -> bool) -> Compound {
        let mut data = self.snapshot(shared, attached, wants).to_nbt_with(wants);
        if wants(SELECTED_ITEM)
            && let Some(selected) = self.inventory.item_by_slot(EquipmentSlot::MainHand)
        {
            data.insert(SELECTED_ITEM.to_owned(), selected.encode());
        }
        data
    }

    pub fn saved_data(&self, shared: &Shared, attached: &Attached) -> Compound {
        self.snapshot(shared, attached, &|_| true).to_nbt()
    }

    fn snapshot<'a>(&'a self, shared: &'a Shared, attached: &'a Attached, wants: &dyn Fn(&str) -> bool) -> PlayerSnapshot<'a> {
        let world = &shared.world;
        let body = &self.movement.body;
        let carried = &self.carried;
        let (experience_progress, experience_level, experience_total) = self.vitals.experience();
        PlayerSnapshot {
            uuid: self.profile.id,
            position: attached.vehicle_spot.map_or(body.position, |[x, z]| [x, body.position[1], z]),
            motion: body.delta,
            rotation: body.rotation,
            fall_distance: body.fall_distance,
            fire: self.timers.fire,
            air: self.entity_data.air(),
            on_ground: body.on_ground,
            invulnerable: carried.invulnerable,
            portal_cooldown: self.timers.portal_cooldown,
            invulnerable_time: self.timers.invulnerable_time,
            no_gravity: body.no_gravity(),
            ticks_frozen: self.entity_data.ticks_frozen(),
            health: self.entity_data.health(),
            hurt_time: self.timers.hurt_time,
            death_time: self.combat.death_time,
            absorption: self.entity_data.absorption(),
            impulse_grace: self.timers.impulse_grace,
            attributes: if wants("attributes") { self.attributes.saved() } else { Vec::new() },
            fall_flying: self.entity_data.fall_flying(),
            equipment: if wants("equipment") { self.inventory.saved_equipment() } else { Vec::new() },
            inventory: if wants("Inventory") || wants("equipment") { self.inventory.saved_items() } else { Vec::new() },
            selected_slot: self.inventory.selected_slot(),
            sleep_timer: self.timers.sleep_timer,
            sleeping_pos: self.entity_data.sleeping_pos(),
            experience_progress,
            experience_level,
            experience_total,
            xp_seed: carried.xp_seed,
            score: self.entity_data.score(),
            food_level: self.food.level(),
            food_tick_timer: self.food.tick_timer(),
            saturation: self.food.saturation(),
            exhaustion: self.food.exhaustion(),
            abilities: self.abilities.snapshot(),
            ender_items: if wants("EnderItems") {
                carried
                    .ender_items
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, stack)| Some((slot as u8, stack.as_ref()?)))
                    .collect()
            } else {
                Vec::new()
            },
            warden: self.timers.warden,
            game_type: i32::from(self.game_mode),
            previous_game_type: carried.previous_game_type,
            seen_credits: carried.seen_credits,
            recipe_book: if wants("recipeBook") { self.recipe_book.snapshot() } else { SnapshotRecipeBook { settings: [false; 8], recipes: Vec::new(), to_be_displayed: Vec::new() } },
            dimension: &world.levels[self.level].name,
            spawn_extra_particles_on_fall: carried.spawn_extra_particles_on_fall,
            tags: carried.entity_tags(),
            kept: &carried.kept,
            combat: self.combat_nbt(),
            root_vehicle: attached.root_vehicle.as_ref(),
            ender_pearls: &attached.ender_pearls,
            post_effects: &carried.post_effects,
        }
    }
}

pub(in crate::game) fn saved_respawn(kept:&Compound)->Option<RespawnConfig>{
    let respawn = kept.compound(RESPAWN)?;
    let spawn = Spawn::from_nbt(respawn)?;
    Some(RespawnConfig {
        dimension: spawn.dimension,
        position: [spawn.x, spawn.y, spawn.z],
        yaw: spawn.yaw,
        pitch: spawn.pitch,
        forced: respawn.boolean(FORCED).unwrap_or(false),
    })
}
