use calcite_math::java_clamp;
use calcite_math::JavaFloat;
use crate::outbox::Outbox;
use calcite_protocol::play;
use calcite_world::{SavedAbilities, SavedPlayer, SnapshotAbilities};


use super::entity_data::EntityData;
use super::food::Food;
use crate::config::Play;
use crate::game::send;

const CREATIVE: u8 = 1;
const ADVENTURE: u8 = 2;
const SPECTATOR: u8 = 3;
const INVULNERABLE: u8 = 1;
const FLYING: u8 = 2;
const MAY_FLY: u8 = 4;
const INSTABUILD: u8 = 8;
const NEVER_SENT_HEALTH: f32 = -1.0e8;
const NEVER_SENT: i32 = -99_999_999;
const RESEND: i32 = -1;
const LEVEL_UP_SOUND_LEVELS: i32 = 5;
const LEVEL_UP_SOUND_COOLDOWN: f32 = 100.0;
const LEVEL_UP_FULL_VOLUME_LEVEL: i32 = 30;
const LEVEL_UP_VOLUME: f32 = 0.75;

pub struct Abilities {
    invulnerable: bool,
    flying: bool,
    may_fly: bool,
    instabuild: bool,
    may_build: bool,
    flying_speed: f32,
    pub walking_speed: f32,
}

impl Abilities {
    pub fn load(saved: Option<&SavedAbilities>, game_mode: u8, play: &Play) -> Abilities {
        let mut abilities = Abilities {
            invulnerable: false,
            flying: saved.and_then(|saved| saved.flying).unwrap_or(false),
            may_fly: false,
            instabuild: false,
            may_build: true,
            flying_speed: saved
                .and_then(|saved| saved.flying_speed)
                .unwrap_or(play.flying_speed),
            walking_speed: saved
                .and_then(|saved| saved.walking_speed)
                .unwrap_or(play.walking_speed),
        };
        abilities.update_for(game_mode);
        abilities
    }

    pub fn instabuild(&self) -> bool {
        self.instabuild
    }

    pub fn update_for(&mut self, game_mode: u8) {
        let creative = game_mode == CREATIVE;
        let spectator = game_mode == SPECTATOR;
        self.may_fly = creative || spectator;
        self.instabuild = creative;
        self.invulnerable = creative || spectator;
        if spectator {
            self.flying = true;
        } else if !creative {
            self.flying = false;
        }
        self.may_build = game_mode < ADVENTURE;
    }

    pub fn flying(&self) -> bool {
        self.flying
    }

    pub fn may_build(&self) -> bool {
        self.may_build
    }

    pub fn may_fly(&self) -> bool {
        self.may_fly
    }

    pub fn invulnerable(&self) -> bool {
        self.invulnerable
    }

    pub fn snapshot(&self) -> SnapshotAbilities {
        SnapshotAbilities {
            invulnerable: self.invulnerable,
            flying: self.flying,
            may_fly: self.may_fly,
            instabuild: self.instabuild,
            may_build: self.may_build,
            flying_speed: self.flying_speed,
            walking_speed: self.walking_speed,
        }
    }

    pub(super) fn allow_flight(&mut self,allowed:bool){
        self.may_fly=allowed;
        if !allowed{self.flying=false;}
    }

    pub(super) fn set_invulnerable(&mut self,value:bool){self.invulnerable=value;}
    pub(super) fn set_flying_speed(&mut self,speed:f32){self.flying_speed=speed;}

    pub fn request_flying(&mut self, flying: bool) {
        self.flying = flying && self.may_fly;
    }

    pub fn packet(&self) -> Vec<u8> {
        let flags = [
            (self.invulnerable, INVULNERABLE),
            (self.flying, FLYING),
            (self.may_fly, MAY_FLY),
            (self.instabuild, INSTABUILD),
        ]
        .into_iter()
        .filter(|(set, _)| *set)
        .fold(0, |flags, (_, flag)| flags | flag);
        play::player_abilities(flags, self.flying_speed, self.walking_speed)
    }
}

impl super::PlayListener {
    pub(super) fn send_health(&mut self, commands: &Outbox) {
        let mut health = self.health();
        if self.health_scaled {
            let maximum = self.max_health();
            health = if maximum > 0.0 { (f64::from(health) / f64::from(maximum) * self.health_scale) as f32 } else { 0.0 };
        }
        self.vitals.send_health(commands, health, &self.food);
    }
}

pub struct Vitals {
    experience_progress: f32,
    experience_level: i32,
    experience_total: i32,
    last_sent_health: f32,
    last_sent_food: i32,
    last_saturation_zero: bool,
    last_sent_experience: i32,
    last_level_up_time: i32,
}

impl Vitals {
    pub fn experience_level(&self) -> i32 {
        self.experience_level
    }

    pub fn load(saved: Option<&SavedPlayer>, max_health: f32, data: &mut EntityData) -> Vitals {
        let health = saved.and_then(|saved| saved.health).unwrap_or(max_health);
        let value = |field: fn(&SavedPlayer) -> Option<i32>, default: i32| {
            saved.and_then(field).unwrap_or(default)
        };
        let float = |field: fn(&SavedPlayer) -> Option<f32>, default: f32| {
            saved.and_then(field).unwrap_or(default)
        };
        data.set_health(max_health);
        data.set_health(java_clamp(health, 0.0, max_health));
        data.set_absorption(float(|saved| saved.absorption, 0.0));
        data.set_score(value(|saved| saved.score, 0));
        Vitals {
            experience_progress: float(|saved| saved.experience_progress, 0.0),
            experience_level: value(|saved| saved.experience_level, 0),
            experience_total: value(|saved| saved.experience_total, 0),
            last_sent_health: NEVER_SENT_HEALTH,
            last_sent_food: NEVER_SENT,
            last_saturation_zero: true,
            last_sent_experience: NEVER_SENT,
            last_level_up_time: 0,
        }
    }

    pub fn respawned(kept: Option<&Vitals>, max_health: f32, score: i32, data: &mut EntityData) -> Vitals {
        let mut vitals = Vitals::load(None, max_health, data);
        if let Some(old) = kept {
            vitals.experience_level = old.experience_level;
            vitals.experience_total = old.experience_total;
            vitals.experience_progress = old.experience_progress;
            data.set_score(score);
        }
        vitals
    }

    pub fn resend_after_dimension_change(&mut self) {
        self.last_sent_experience = RESEND;
        self.resend_health();
    }

    pub(super) fn resend_health(&mut self) {
        self.last_sent_health = RESEND as f32;
        self.last_sent_food = RESEND;
    }

    pub fn give_experience_points(&mut self, points: i32, data: &mut EntityData, age: u32) -> Option<f32> {
        if points == 0 {
            return None;
        }
        let mut level_up = None;
        self.last_sent_experience = RESEND;
        data.set_score(data.score().wrapping_add(points));
        self.experience_progress += points as f32 / self.experience_needed() as f32;
        self.experience_total = self
            .experience_total
            .wrapping_add(points)
            .clamp(0, i32::MAX);
        while self.experience_progress < 0.0 {
            let remaining = self.experience_progress * self.experience_needed() as f32;
            let had_levels = self.experience_level > 0;
            self.give_experience_levels(-1, age);
            self.experience_progress = if had_levels {
                1.0 + remaining / self.experience_needed() as f32
            } else {
                0.0
            };
        }
        while self.experience_progress >= 1.0 {
            self.experience_progress =
                (self.experience_progress - 1.0) * self.experience_needed() as f32;
            level_up = level_up.or(self.give_experience_levels(1, age));
            self.experience_progress /= self.experience_needed() as f32;
        }
        level_up
    }

    pub fn give_experience_levels(&mut self, levels: i32, age: u32) -> Option<f32> {
        if levels == 0 {
            return None;
        }
        self.last_sent_experience = RESEND;
        self.experience_level = self.experience_level.saturating_add(levels);
        if self.experience_level < 0 {
            self.experience_level = 0;
            self.experience_progress = 0.0;
            self.experience_total = 0;
        }
        let since = age as f32 - LEVEL_UP_SOUND_COOLDOWN;
        if levels <= 0 || self.experience_level % LEVEL_UP_SOUND_LEVELS != 0 || (self.last_level_up_time as f32) >= since {
            return None;
        }
        self.last_level_up_time = age as i32;
        let level = self.experience_level;
        let loudness = if level > LEVEL_UP_FULL_VOLUME_LEVEL { 1.0 } else { level as f32 / LEVEL_UP_FULL_VOLUME_LEVEL as f32 };
        Some(loudness * LEVEL_UP_VOLUME)
    }

    pub(super) fn set_experience_progress(&mut self,progress:f32){
        if progress!=self.experience_progress{
            self.experience_progress=progress;
            self.last_sent_experience=RESEND;
        }
    }

    pub(super) fn set_experience_total(&mut self,total:i32){self.experience_total=total;}

    pub fn set_experience_points(&mut self, points: i32) -> bool {
        let limit = self.experience_needed() as f32;
        if points >= self.experience_needed() {
            return false;
        }
        let progress = (points as f32 / limit).java_clamp(0.0, (limit - 1.0) / limit);
        self.set_experience_progress(progress);
        true
    }

    pub fn set_experience_levels(&mut self, levels: i32) {
        if levels != self.experience_level {
            self.experience_level = levels;
            self.last_sent_experience = RESEND;
        }
    }

    pub fn experience_points(&self) -> i32 {
        (self.experience_progress * self.experience_needed() as f32).floor() as i32
    }

    fn experience_needed(&self) -> i32 {
        let level = self.experience_level;
        if level >= 30 {
            (level - 30).wrapping_mul(9).wrapping_add(112)
        } else if level >= 15 {
            37 + (level - 15) * 5
        } else {
            7 + level * 2
        }
    }

    pub fn experience(&self) -> (f32, i32, i32) {
        (
            self.experience_progress,
            self.experience_level,
            self.experience_total,
        )
    }

    fn send_health(&mut self, commands: &Outbox, health: f32, food: &Food) {
        let saturation_zero = food.saturation() == 0.0;
        if health != self.last_sent_health
            || food.level() != self.last_sent_food
            || saturation_zero != self.last_saturation_zero
        {
            send(
                commands,
                play::set_health(health, food.level(), food.saturation()),
            );
            self.last_sent_health = health;
            self.last_sent_food = food.level();
            self.last_saturation_zero = saturation_zero;
        }
    }

    pub fn send_experience(&mut self, commands: &Outbox) {
        if self.experience_total != self.last_sent_experience {
            self.last_sent_experience = self.experience_total;
            send(
                commands,
                play::set_experience(
                    self.experience_progress,
                    self.experience_level,
                    self.experience_total,
                ),
            );
        }
    }
}

pub fn heal(data: &mut EntityData, amount: f32, max_health: f32) {
    let health = data.health();
    if health > 0.0 {
        data.set_health(java_clamp(health + amount, 0.0, max_health));
    }
}

