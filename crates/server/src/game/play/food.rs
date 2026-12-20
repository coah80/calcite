use calcite_world::SavedPlayer;

use super::PlayListener;
use super::sight::Signal;
use crate::game::{Game, Shared};
use crate::messages::ConnectionId;
use calcite_plugins::{Change, Item};
use super::entity_data::EntityData;
use super::vitals::heal;
use crate::config::Play;

const MAX_FOOD: i32 = 20;
const NEARLY_FULL: i32 = 18;
const MAX_EXHAUSTION: f32 = 40.0;
const EXHAUSTION_PER_POINT: f32 = 4.0;
const SATURATED_HEAL_TICKS: i32 = 10;
const HUNGRY_HEAL_TICKS: i32 = 80;
const STARVE_TICKS: i32 = 80;
const STARVE_HEALTH: f32 = 10.0;
const NORMAL: u8 = 2;
const HARD: u8 = 3;
const SATURATION_PER_HEALTH: f32 = 6.0;
const HUNGRY_HEAL_EXHAUSTION: f32 = 6.0;
const PEACEFUL_HEAL_TICKS: u32 = 20;
const PEACEFUL_FOOD_TICKS: u32 = 10;
const MAX_PEACEFUL_SATURATION: f32 = 20.0;

pub struct Regeneration {
    pub peaceful: bool,
    pub difficulty: u8,
    pub natural: bool,
}

pub struct Food {
    level: i32,
    saturation: f32,
    exhaustion: f32,
    tick_timer: i32,
}

impl Game {
    pub(in crate::game) fn change_player_food(&mut self, id: ConnectionId, delta: i32, saturation: Option<f32>, item: Option<Item>) {
        let Some(player) = self.player(id) else { return };
        let uuid = player.uuid();
        let old = player.food.level;
        let proposed = (old + delta).clamp(0, MAX_FOOD);
        let change = self.with_plugins(|vm, game| vm.food_change(game, uuid, proposed, item));
        self.with_player(id, |player, commands, _| {
            if !matches!(change, Change::Cancel) {
                let new = match change { Change::Replace(n) => n, _ => proposed };
                if let Some(saturation) = saturation {
                    let amount = if new == proposed { saturation } else if delta > 0 {
                        saturation * (new - old) as f32 / delta as f32
                    } else { 0.0 };
                    player.food.add(new - player.food.level, amount);
                } else {
                    player.food.set_level(new);
                }
            }
            player.vitals.resend_health();
            player.send_health(commands);
        });
    }
}

impl PlayListener {
    pub(super) fn add_food(&mut self, delta: i32, saturation: Option<f32>, item: Option<&calcite_items::ItemStack>, shared: &Shared) {
        if shared.inventory_hooks.food {
            self.signal(Signal::Food(delta, saturation, item.and_then(Item::from_stack).map(Box::new)));
        } else if let Some(saturation) = saturation {
            self.food.add(delta, saturation);
        } else {
            self.food.set_level(self.food.level + delta);
        }
    }

    pub(super) fn eat(&mut self, nutrition: i32, modifier: f32, shared: &Shared) {
        self.add_food(nutrition, Some(nutrition as f32 * modifier * 2.0), None, shared);
    }
}

impl Food {
    pub fn load(saved: Option<&SavedPlayer>, play: &Play) -> Food {
        Food {
            level: saved.and_then(|saved| saved.food_level).unwrap_or(play.food),
            saturation: saved.and_then(|saved| saved.saturation).unwrap_or(play.saturation),
            exhaustion: saved.and_then(|saved| saved.exhaustion).unwrap_or(0.0),
            tick_timer: saved.and_then(|saved| saved.food_tick_timer).unwrap_or(0),
        }
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    pub fn saturation(&self) -> f32 {
        self.saturation
    }

    pub fn exhaustion(&self) -> f32 {
        self.exhaustion
    }

    pub fn tick_timer(&self) -> i32 {
        self.tick_timer
    }

    pub(super) fn set_level(&mut self, level:i32){
        self.level=level.clamp(0,MAX_FOOD);
    }

    pub(super) fn set_saturation(&mut self,saturation:f32){
        self.saturation=saturation;
    }

    pub(super) fn set_exhaustion(&mut self,exhaustion:f32){
        self.exhaustion=exhaustion.min(MAX_EXHAUSTION);
    }

    pub fn add_exhaustion(&mut self, amount: f32) {
        self.exhaustion = (self.exhaustion + amount).min(MAX_EXHAUSTION);
    }

    fn add(&mut self, food: i32, saturation: f32) {
        self.level = (food + self.level).clamp(0, MAX_FOOD);
        self.saturation = (saturation + self.saturation).max(0.0).min(self.level as f32);
    }

    pub fn needs_food(&self) -> bool {
        self.level < MAX_FOOD
    }

    pub fn cause_exhaustion(&mut self, amount: f32, invulnerable: bool) {
        if !invulnerable {
            self.add_exhaustion(amount);
        }
    }

    pub fn regenerate_peacefully(&mut self, tick_count: u32, regeneration: &Regeneration, max_health: f32, data: &mut EntityData) -> bool {
        if !regeneration.peaceful || !regeneration.natural {
            return false;
        }
        if tick_count.is_multiple_of(PEACEFUL_HEAL_TICKS) {
            if data.health() < max_health {
                heal(data, 1.0, max_health);
            }
            if self.saturation < MAX_PEACEFUL_SATURATION {
                self.saturation += 1.0;
            }
        }
        tick_count.is_multiple_of(PEACEFUL_FOOD_TICKS) && self.needs_food()
    }

    pub fn exhaust(&mut self, regeneration: &Regeneration) -> bool {
        if self.exhaustion > EXHAUSTION_PER_POINT {
            self.exhaustion -= EXHAUSTION_PER_POINT;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if !regeneration.peaceful {
                return self.level > 0;
            }
        }
        false
    }

    pub fn tick(&mut self, regeneration: &Regeneration, max_health: f32, data: &mut EntityData) -> bool {
        let health = data.health();
        let hurt = health > 0.0 && health < max_health;
        if regeneration.natural && self.saturation > 0.0 && hurt && self.level >= MAX_FOOD {
            self.tick_timer += 1;
            if self.tick_timer >= SATURATED_HEAL_TICKS {
                let spent = self.saturation.min(SATURATION_PER_HEALTH);
                heal(data, spent / SATURATION_PER_HEALTH, max_health);
                self.add_exhaustion(spent);
                self.tick_timer = 0;
            }
        } else if regeneration.natural && self.level >= NEARLY_FULL && hurt {
            self.tick_timer += 1;
            if self.tick_timer >= HUNGRY_HEAL_TICKS {
                heal(data, 1.0, max_health);
                self.add_exhaustion(HUNGRY_HEAL_EXHAUSTION);
                self.tick_timer = 0;
            }
        } else if self.level <= 0 {
            self.tick_timer += 1;
            if self.tick_timer >= STARVE_TICKS {
                self.tick_timer = 0;
                return health > STARVE_HEALTH
                    || regeneration.difficulty == HARD
                    || health > 1.0 && regeneration.difficulty == NORMAL;
            }
        } else {
            self.tick_timer = 0;
        }
        false
    }
}
