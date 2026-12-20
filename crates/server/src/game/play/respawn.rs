use calcite_math::JavaFloat;
use crate::outbox::Outbox;
use calcite_data::attribute_ids::MAX_HEALTH;
use calcite_data::game_rule_ids::KEEP_INVENTORY;
use calcite_java::mth::wrap_degrees;
use calcite_world::Spawn;
use calcite_protocol::play;
use calcite_random::RandomSource;


use super::body::{Body, NEW_ENTITY_TURN};
use super::combat::{Arena, Combat};
use super::effects::Effects;
use super::entity_data::EntityData;
use super::equipment::Equipment;
use super::food::Food;
use super::inventory::Inventory;
use super::level_info::compass_packet;
use super::level_info::{common_spawn_info, send_level_info, send_spawn_packet};
use super::menu::Menus;
use super::permissions::send_permission_level;
use super::scores::Recorded;
use super::swing::Swinging;
use super::timers::Timers;
use super::vitals::{Abilities, Vitals};
use super::{PlayListener, SPECTATOR};
use crate::game::{Shared, send};
use crate::world::respawn::Arrival;

const NO_RESPAWN_BLOCK: u8 = 0;
const PITCH_LIMIT: f32 = 90.0;
const KEEP_NOTHING: u8 = 0;
const KEEP_ATTRIBUTE_MODIFIERS: u8 = 1;

pub fn respawn_data(dimension: String, [x, y, z]: [i32; 3], [yaw, pitch]: [f32; 2]) -> Spawn {
    Spawn {
        dimension,
        x,
        y,
        z,
        yaw: wrap_degrees(yaw),
        pitch: pitch.java_clamp(-PITCH_LIMIT, PITCH_LIMIT),
    }
}

pub struct Rebirth {
    pub level: usize,
    pub arrival: Arrival,
    pub missing_block: bool,
    pub keep_all: bool,
    pub restored_id: i32,
}

impl PlayListener {
    pub fn respawn(&mut self, rebirth: &Rebirth, now: u64, arena: &mut Arena) {
        let (commands, shared) = (arena.commands, arena.shared);
        let play = &shared.settings.play;
        let keep = rebirth.keep_all || shared.world.rules.boolean(KEEP_INVENTORY) || self.game_mode == SPECTATOR;
        self.level = rebirth.level;
        self.life += 1;
        self.last_action = now;
        self.abilities = Abilities::load(None, shared.settings.default_game_mode, play);
        self.abilities.update_for(self.game_mode);
        send(commands, self.abilities.packet());
        self.attributes = self.attributes.respawned(rebirth.keep_all);
        if self.health_scaled {
            self.attributes.resend_max_health();
        }
        let mut entity_data = EntityData::default();
        entity_data.set_client_options(&self.information);
        let max_health = self.attributes.value(MAX_HEALTH) as f32;
        let respawn=self.combat.respawn_state.take().filter(|_|!rebirth.keep_all);
        let keep_level=respawn.map_or(keep,|state|state.keep_level);
        let kept_vitals = keep_level.then_some(&self.vitals);
        self.vitals = Vitals::respawned(kept_vitals, max_health, self.entity_data.score(), &mut entity_data);
        if !keep_level&&let Some(state)=respawn{
            self.vitals.set_experience_levels(state.new_level.max(0));
            self.vitals.set_experience_total(state.new_total.max(0));
            if state.new_exp>0{self.vitals.give_experience_points(state.new_exp,&mut entity_data,self.timers.age);}
        }
        if rebirth.keep_all {
            entity_data.set_health(self.entity_data.health().java_clamp(0.0, max_health));
        }
        let warden = self.timers.warden;
        self.timers = Timers::load(None, &mut entity_data);
        self.timers.warden = warden;
        self.entity_data = entity_data;
        let fresh = Effects::default();
        let look = crate::game::effect_rules::effect_look(&fresh);
        self.entity_data.update_invisibility(self.game_mode == SPECTATOR, true, look);
        if rebirth.keep_all {
            let kept = self.effects.take_copies();
            self.restore_effects(kept, rebirth.restored_id, arena);
        } else {
            self.food = Food::load(None, play);
            self.effects = Effects::default();
            self.portaling = Default::default();
        }
        if !respawn.map_or(keep,|state|state.keep_inventory) {
            self.inventory = Inventory::load(None);
        }
        self.menus = Menus::new(&self.inventory, &shared.world.levels[rebirth.level]);
        self.equipment = Equipment::new();
        self.combat = Combat::reborn(self.combat.last_death.take());
        self.carried = self.carried.respawned(!rebirth.missing_block);
        self.refresh_shoulder_parrots();
        self.random = calcite_random::LegacyRandom::new(calcite_random::unique_seed());
        calcite_random::seed_entity(&mut self.random, rebirth.restored_id);
        let head = self.random.next_float() * NEW_ENTITY_TURN;
        self.swinging = Swinging::default();
        self.attacking = Default::default();
        self.camera = None;
        self.recorded = Recorded::default();
        self.restart_first_tick();
        self.interaction = self.interaction.reborn();
        self.item_use = Default::default();
        let Arrival { position, yaw, pitch } = rebirth.arrival;
        let mut body = Body::spawned(position, [yaw, pitch], [0.0; 3]);
        body.head = head;
        self.movement.respawn(body);
        if rebirth.missing_block {
            send(commands, play::game_event(NO_RESPAWN_BLOCK, 0.0));
        }
        let game_modes = (self.game_mode, self.carried.previous_game_type());
        let last_death = self.combat.last_death.as_ref();
        let spawn = common_spawn_info(&shared.world, self.level, game_modes, last_death, self.timers.portal_cooldown);
        let kept = if rebirth.keep_all { KEEP_ATTRIBUTE_MODIFIERS } else { KEEP_NOTHING };
        send_spawn_packet(commands, play::respawn(&spawn, kept), "respawn");
        self.movement.teleport_after_respawn(commands);
        let world = &shared.world;
        send(commands, compass_packet(world,self.compass_target));
        send(commands, play::change_difficulty(shared.difficulty(), world.data.difficulty_locked));
        let (progress, level, total) = self.vitals.experience();
        send(commands, play::set_experience(progress, level, total));
        for packet in self.active_effect_packets() {
            send(commands, packet);
        }
        send(commands, self.carried.post_effects_packet());
        send_level_info(commands, shared, self.level, self.player_time, self.player_rain,
            self.compass_target, self.personal_border.as_deref());
        send_permission_level(commands, self.entity_id, shared.players.op_level(self.profile.id), &self.plugin_commands);
    }

    pub fn finish_respawn(&mut self, commands: &Outbox, shared: &Shared) {
        let packet = self.inventory_content_packet(shared);
        send(commands, packet);
    }

    pub fn respawn_config(&self) -> Option<crate::world::respawn::RespawnConfig> {
        self.carried.respawn_config()
    }

    pub fn wants_respawn(&self) -> bool {
        self.entity_data.health() <= 0.0
    }

    pub fn standing_size(&self, shared: &Shared) -> crate::physics::Dimensions {
        shared.settings.play.poses.standing
    }
}
