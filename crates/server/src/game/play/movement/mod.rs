mod accepting;
mod floating;
mod support;
mod teleporting;



use crate::outbox::Outbox;
use super::body::{Body, Landing, Physique, Place};
use crate::game::entities::wetness::{Pushing, Wetness};
use crate::log::Journal;

pub(super) use accepting::invalid;
pub(super) use floating::maximum_flying_ticks;

const CLIENT_LOAD_TICKS: i32 = 60;

pub struct Situation<'a> {
    pub place: Place<'a>,
    pub physique: Physique,
    pub game_mode: u8,
    pub sleeping: bool,
    pub impulse_grace: bool,
    pub first_tick: bool,
    pub may_fly: bool,
    pub allow_flight: bool,
    pub movement_check: bool,
    pub elytra_movement_check: bool,
    pub runs_normally: bool,
    pub passenger: bool,
    pub dying: bool,
    pub spinning: bool,
    pub name: &'a str,
    pub commands: &'a Outbox,
    pub journal: &'a Journal,
}

#[derive(Clone)]
pub struct Movement {
    pub body: Body,
    pub wetness: Wetness,
    splash: Option<[f64; 3]>,
    first_good: [f64; 3],
    last_good: [f64; 3],
    awaiting_position: Option<[f64; 3]>,
    pub(in crate::game::play) plugin_teleport:bool,
    awaiting_teleport: i32,
    awaiting_teleport_time: i32,
    tick_count: i32,
    received_move_packets: i32,
    known_move_packets: i32,
    received_position_this_tick: bool,
    received_movement_this_tick: bool,
    known_movement: [f64; 3],
    vehicle_movement: Option<[f64; 3]>,
    client_is_floating: bool,
    above_ground_ticks: i32,
    last_support_send: i32,
    load_timeout: i32,
    waiting_for_respawn: bool,
    pub changing_dimension: bool,
    pub won_game: bool,
    landing: Option<Landing>,
}

pub enum Moved {
    Stayed,
    Accepted { active: bool, delta: [f64; 3] },
}

pub enum Step {
    Moved(Moved),
    Jumped(Stride),
}

#[derive(Clone, Copy)]
pub struct Stride {
    target: [f64; 3],
    rotation: [f32; 2],
    on_ground: bool,
    horizontal_collision: bool,
}

impl Movement {
    pub fn connection_ticks(&self) -> i32 {
        self.tick_count
    }

    pub fn new(body: Body, first_teleport: i32) -> Movement {
        let position = body.position;
        Movement {
            body,
            wetness: Wetness::default(),
            splash: None,
            first_good: [0.0; 3],
            last_good: [0.0; 3],
            awaiting_position: Some(position),
            plugin_teleport:false,
            awaiting_teleport: first_teleport,
            awaiting_teleport_time: 0,
            tick_count: 0,
            received_move_packets: 0,
            known_move_packets: 0,
            received_position_this_tick: false,
            received_movement_this_tick: false,
            known_movement: [0.0; 3],
            vehicle_movement: None,
            client_is_floating: false,
            above_ground_ticks: 0,
            last_support_send: 0,
            load_timeout: CLIENT_LOAD_TICKS,
            waiting_for_respawn: false,
            changing_dimension: false,
            won_game: false,
            landing: None,
        }
    }

    pub fn awaiting_position(&self) -> bool {
        self.awaiting_position.is_some()
    }

    pub fn take_landing(&mut self) -> Option<Landing> {
        self.landing.take()
    }

    pub fn take_splash(&mut self) -> Option<[f64; 3]> {
        self.splash.take()
    }

    pub fn update_fluid_interaction(&mut self, situation: &Situation) {
        let place = &situation.place;
        let pushing = if situation.physique.flying() { Pushing::None } else { Pushing::Player };
        let level = &place.world.levels[place.level];
        let area = self.body.area(place.size);
        if let Some(delta) = self.wetness.update(&mut self.body, level, (area, place.size), situation.first_tick, pushing) {
            self.splash = Some(delta);
        }
    }

    pub fn client_loaded(&self) -> bool {
        !self.waiting_for_respawn && self.load_timeout <= 0
    }

    pub fn mark_unloaded_after_death(&mut self) {
        self.waiting_for_respawn = true;
    }

    pub fn respawn(&mut self, body: Body) {
        self.body = body;
    }

    pub fn mark_client_loaded(&mut self) {
        self.load_timeout = 0;
    }

    pub fn tick_load_timeout(&mut self) {
        if self.load_timeout > 0 {
            self.load_timeout -= 1;
        }
    }

    pub fn client_tick_ended(&mut self) {
        if !self.received_movement_this_tick {
            self.known_movement = [0.0; 3];
        }
        self.received_movement_this_tick = false;
        self.received_position_this_tick = false;
    }

    pub fn known_movement(&self) -> [f64; 3] {
        self.vehicle_movement.unwrap_or(self.known_movement)
    }

    pub fn own_known_movement(&self) -> [f64; 3] {
        self.known_movement
    }

    pub fn set_vehicle_movement(&mut self, movement: Option<[f64; 3]>) {
        self.vehicle_movement = movement;
    }

    pub fn note_known_movement(&mut self, delta: [f64; 3]) {
        self.known_movement = delta;
        self.received_movement_this_tick = true;
    }

    pub(in crate::game::play) fn reset_position(&mut self) {
        self.first_good = self.body.position;
        self.last_good = self.body.position;
    }

    pub fn begin_tick(&mut self) {
        self.reset_position();
    }

    pub fn settle(&mut self, place: &Place, context: &calcite_physics::CollisionContext) {
        let [dx, dy, dz] = self.body.delta;
        self.body.delta = [dx, dy * 0.0, dz];
        self.body.set_on_ground(place, context, true);
    }
}
