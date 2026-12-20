use crate::outbox::Outbox;
use calcite_nbt::Tag;
use calcite_protocol::play;


use super::advancements::Broadcast;
use super::level_info::{common_spawn_info, send_level_info, send_spawn_packet};
use super::permissions::send_permission_level;
use super::relative::Relatives;
use super::PlayListener;
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send};
use crate::world::portal_kind::{NETHER, OVERWORLD};

const KEEP_ALL: u8 = 3;
const NO_RESPAWN_BLOCK: u8 = 0;
const PORTAL_TRAVEL_EVENT: i32 = 1032;
const ENTERED_NETHER: &str = "entered_nether_pos";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    Quiet,
    PortalSound,
}

#[derive(Clone, Copy)]
pub struct Transition {
    pub level: usize,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub relatives: Relatives,
    pub missing_respawn_block: bool,
    pub arrival: Arrival,
}

impl PlayListener {
    pub fn warn_missing_respawn_block(&self, transition: &Transition, commands: &Outbox) {
        if transition.missing_respawn_block {
            send(commands, play::game_event(NO_RESPAWN_BLOCK, 0.0));
        }
    }

    pub fn teleport_within_level(&mut self, transition: &Transition, commands: &Outbox) {
        self.movement.relocate(commands, transition.position, transition.rotation, transition.relatives);
        play_arrival(transition, commands);
    }

    pub fn begin_dimension_change(&mut self, transition: &Transition, commands: &Outbox, shared: &Shared) {
        self.movement.changing_dimension = true;
        let game_modes = (self.game_mode, self.carried.previous_game_type());
        let last_death = self.combat.last_death.as_ref();
        let spawn = common_spawn_info(&shared.world, transition.level, game_modes, last_death, self.timers.portal_cooldown);
        send_spawn_packet(commands, play::respawn(&spawn, KEEP_ALL), "respawn");
        send(commands, play::change_difficulty(shared.difficulty(), shared.world.data.difficulty_locked));
        send_permission_level(commands, self.entity_id, shared.players.op_level(self.profile.id), &self.plugin_commands);
    }

    pub fn leave_level_chunks(&mut self) {
        self.chunks.forget_all();
    }

    pub fn arrive_in_level(&mut self, transition: &Transition, commands: &Outbox, shared: &Shared) {
        let from = &shared.world.levels[self.level].name;
        let to = &shared.world.levels[transition.level].name;
        if from == OVERWORLD && to == NETHER {
            self.set_entered_nether(Some(self.movement.body.position));
        }
        self.stir();
        self.level = transition.level;
        self.movement.relocate(commands, transition.position, transition.rotation, transition.relatives);
    }

    pub fn finish_dimension_change(
        &mut self,
        (old_level, transition): (usize, &Transition),
        commands: &Outbox,
        shared: &mut Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        let from = shared.world.levels[old_level].name.clone();
        let to = shared.world.levels[self.level].name.clone();
        let travelled = self.entered_nether().filter(|_| from == NETHER && to == OVERWORLD);
        let position = self.movement.body.position;
        let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
        advancements.changed_dimension(&from, &to, &mut rewards);
        if let Some(entered) = travelled {
            advancements.nether_travel(entered, position, &mut rewards);
        }
        if to != NETHER {
            self.set_entered_nether(None);
        }
        self.stop_using_item();
        send(commands, self.abilities.packet());
        send_level_info(commands, shared, self.level, self.player_time, self.player_rain,
            self.compass_target, self.personal_border.as_deref());
        let content = self.inventory_content_packet(shared);
        send(commands, content);
        send(commands, play::set_held_slot(self.inventory.selected_slot()));
        for packet in self.active_effect_packets() {
            send(commands, packet);
        }
        send(commands, self.carried.post_effects_packet());
        play_arrival(transition, commands);
        self.vitals.resend_after_dimension_change();
    }

    pub fn trigger_changed_dimension(&mut self, (from, to): (&str, &str), commands: &Outbox, shared: &Shared, board: &Scoreboard, announcements: &mut Vec<Broadcast>) {
        let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
        advancements.changed_dimension(from, to, &mut rewards);
    }

    fn entered_nether(&self) -> Option<[f64; 3]> {
        let Some(Tag::List(values)) = self.carried.kept().get(ENTERED_NETHER) else {
            return None;
        };
        let coordinates: Vec<f64> = values.iter().filter_map(|value| if let Tag::Double(value) = value { Some(*value) } else { None }).collect();
        coordinates.try_into().ok()
    }

    fn set_entered_nether(&mut self, position: Option<[f64; 3]>) {
        let kept = self.carried.kept_mut();
        match position {
            Some(position) => {
                kept.insert(ENTERED_NETHER.to_owned(), Tag::List(position.map(Tag::Double).to_vec()));
            }
            None => {
                kept.remove(ENTERED_NETHER);
            }
        }
    }
}

fn play_arrival(transition: &Transition, commands: &Outbox) {
    if transition.arrival == Arrival::PortalSound {
        send(commands, play::level_event(PORTAL_TRAVEL_EVENT, 0, 0, false));
    }
}
