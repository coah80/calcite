use calcite_math::JavaFloat;
use calcite_data::game_rule_ids::ADVANCE_WEATHER;
use calcite_protocol::play;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::Weather;

use super::{Game, send};

const START_RAINING: u8 = 1;
const STOP_RAINING: u8 = 2;
const RAIN_LEVEL_CHANGE: u8 = 7;
const THUNDER_LEVEL_CHANGE: u8 = 8;
const LEVEL_STEP: f32 = 0.01;
pub const RAIN_DELAY: (i32, i32) = (12_000, 180_000);
pub const RAIN_DURATION: (i32, i32) = (12_000, 24_000);
const THUNDER_DELAY: (i32, i32) = (12_000, 180_000);
pub const THUNDER_DURATION: (i32, i32) = (3_600, 15_600);

pub fn sample(random: &mut LegacyRandom, (min, max): (i32, i32)) -> i32 {
    random.next_int_between_inclusive(min, max)
}

fn step(level: f32, rising: bool) -> f32 {
    let moved = if rising { level + LEVEL_STEP } else { level - LEVEL_STEP };
    moved.java_clamp(0.0, 1.0)
}

pub(super) fn send_weather(commands:&crate::outbox::Outbox,world:&crate::world::World,level:usize,rain:Option<bool>,entering:bool){
    let sky=&world.levels[level].weather;
    let raining=rain.unwrap_or_else(||sky.is_raining());
    if entering && !raining && rain.is_none(){return;}
    let intensity=rain.map_or_else(||sky.rain_level(),|r|if r{1.0}else{0.0});
    let thunder=if rain==Some(false){0.0}else{sky.thunder_level()};
    send(commands,play::game_event(if raining{START_RAINING}else{STOP_RAINING},0.0));
    send(commands,play::game_event(RAIN_LEVEL_CHANGE,intensity));
    send(commands,play::game_event(THUNDER_LEVEL_CHANGE,thunder));
}

fn advance_timers(weather: &Weather, random: &mut LegacyRandom) -> calcite_plugins::Weather {
    let mut clear_weather_time = weather.clear_weather_time();
    let mut thunder_time = weather.thunder_time();
    let mut rain_time = weather.rain_time();
    let mut thundering = weather.thundering();
    let mut raining = weather.raining();
    if clear_weather_time > 0 {
        clear_weather_time -= 1;
        thunder_time = if thundering { 0 } else { 1 };
        rain_time = if raining { 0 } else { 1 };
        thundering = false;
        raining = false;
    } else {
        if thunder_time > 0 {
            thunder_time -= 1;
            if thunder_time == 0 {
                thundering = !thundering;
            }
        } else {
            thunder_time = sample(random, if thundering { THUNDER_DURATION } else { THUNDER_DELAY });
        }
        if rain_time > 0 {
            rain_time -= 1;
            if rain_time == 0 {
                raining = !raining;
            }
        } else {
            rain_time = sample(random, if raining { RAIN_DURATION } else { RAIN_DELAY });
        }
    }
    calcite_plugins::Weather { clear_ticks: clear_weather_time, rain_ticks: rain_time, thunder_ticks: thunder_time, raining, thundering }
}

impl Game {
    pub(super) fn advance_weather_cycle(&mut self, index: usize) {
        let world = &mut self.shared.world;
        if world.rules.boolean(ADVANCE_WEATHER) && world.levels[index].weather.can_have_weather {
            let next = advance_timers(&world.weather, &mut world.levels[index].random);
            self.change_weather(index, "NATURAL", next);
        }
        let world = &mut self.shared.world;
        let level = &mut world.levels[index];
        let was_raining = level.weather.is_raining();
        if level.weather.can_have_weather {
            let sky = &mut level.weather;
            sky.old_thunder = sky.thunder;
            sky.thunder = step(sky.thunder, world.weather.thundering());
            sky.old_rain = sky.rain;
            sky.rain = step(sky.rain, world.weather.raining());
        }
        let sky = &level.weather;
        let mut in_level = Vec::new();
        if sky.old_rain != sky.rain {
            in_level.push(play::game_event(RAIN_LEVEL_CHANGE, sky.rain));
        }
        if sky.old_thunder != sky.thunder {
            in_level.push(play::game_event(THUNDER_LEVEL_CHANGE, sky.thunder));
        }
        let mut everyone = Vec::new();
        if was_raining != sky.is_raining() {
            everyone.push(play::game_event(if was_raining { STOP_RAINING } else { START_RAINING }, 0.0));
            everyone.push(play::game_event(RAIN_LEVEL_CHANGE, sky.rain));
            everyone.push(play::game_event(THUNDER_LEVEL_CHANGE, sky.thunder));
        }
        for (id, player) in self.in_game() {
            if player.player_rain.is_some(){continue;}
            let local: &[Vec<u8>] = if player.level_index() == index { &in_level } else { &[] };
            for packet in local.iter().chain(&everyone) {
                send(&self.peers[&id].commands, packet.clone());
            }
        }
    }
}
