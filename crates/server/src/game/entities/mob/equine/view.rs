use calcite_ai::{HorseView, Passenger};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::view::MobCtx;
use super::super::voice::Voice;
use super::steed::{EATING, STAND_TICKS, STANDING, Steed, TAME};
use super::{AMBIENT_INTERVAL, Breed, SOUND_VOLUME};
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;

const TAMED_EVENT: u8 = 7;
const PITCH_SPREAD: f32 = 0.2;
const ADULT_PITCH: f32 = 1.0;
const BABY_PITCH: f32 = 1.5;
const STAND_VOLUME: f32 = 1.0;
const STAND_PITCH: f32 = 1.0;

pub struct SteedCtx<'a> {
    pub steed: &'a mut Steed,
    pub trap: &'a mut super::Trap,
    pub pack: &'a mut super::Pack,
    pub breed: Breed,
    pub flags: u8,
    pub saddled: bool,
    pub dead: bool,
    pub first_passenger: Option<Passenger>,
    pub pose_tick: i64,
    pub pose: i32,
}

impl SteedCtx<'_> {
    fn set(&mut self, flag: u8, on: bool) {
        self.flags = if on { self.flags | flag } else { self.flags & !flag };
    }

    fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

impl<'a> MobCtx<'a> {
    fn horse(&self) -> &SteedCtx<'a> {
        self.steed.as_ref().expect("only equines run horse goals")
    }

    fn horse_mut(&mut self) -> &mut SteedCtx<'a> {
        self.steed.as_mut().expect("only equines run horse goals")
    }

    pub(super) fn horse_sound(&mut self, sound: u32, volume: f32, pitch: f32) {
        if self.data.boolean(SILENT) {
            return;
        }
        let source = NEUTRAL;
        let step = Footstep { sound: sound.into(), volume, pitch, position: self.me.body.position };
        self.effects.push(Effect::Sound(step, source));
    }

    pub(super) fn voice_pitch(&mut self) -> f32 {
        let base = if self.baby { BABY_PITCH } else { ADULT_PITCH };
        (self.random.next_float() - self.random.next_float()) * PITCH_SPREAD + base
    }
}

impl HorseView for MobCtx<'_> {
    fn mob_controlled(&self) -> bool {
        self.horse().breed.mob_controllable() && self.me.carries_mob
    }

    fn tamed(&self) -> bool {
        self.horse().has(TAME)
    }

    fn is_vehicle(&self) -> bool {
        self.carrying
    }

    fn first_passenger(&self) -> Option<Passenger> {
        self.horse().first_passenger
    }

    fn temper(&self) -> i32 {
        self.horse().steed.temper
    }

    fn max_temper(&self) -> i32 {
        self.horse().breed.max_temper()
    }

    fn modify_temper(&mut self, amount: i32) {
        let max = self.horse().breed.max_temper();
        self.horse_mut().steed.modify_temper(amount, max);
    }

    fn tame_with_name(&mut self, player: i32) {
        let Some(owner) = self.players.iter().find(|glimpse| glimpse.glimpse.id == player).map(|glimpse| glimpse.uuid) else {
            return;
        };
        if self.me.world.levels[self.me.level].plugin_events.smp.tame {
            self.effects.push(Effect::tame(owner, |entity, owner| {
                super::steed_of(&mut entity.behavior).owner = Some(owner);
                super::steed::set_flag(&mut entity.data, TAME, true);
            }));
            return;
        }
        let horse = self.horse_mut();
        horse.steed.owner = Some(owner);
        horse.set(TAME, true);
        self.effects.push(Effect::Tamed(owner));
        self.effects.push(Effect::ToTrackers(play::entity_event(self.id, TAMED_EVENT)));
    }

    fn eject_passengers(&mut self) {
        self.effects.push(Effect::Eject);
    }

    fn make_mad(&mut self) {
        if self.horse().has(STANDING) {
            return;
        }
        self.stand_if_possible();
        let Some(sound) = self.horse().breed.angry_sound(self.baby) else {
            return;
        };
        let pitch = self.voice_pitch();
        self.horse_sound(sound, SOUND_VOLUME, pitch);
    }

    fn entity_event(&mut self, event: u8) {
        self.effects.push(Effect::ToTrackers(play::entity_event(self.id, event)));
    }

    fn immobile(&self) -> bool {
        let horse = self.horse();
        if horse.breed.llama() {
            return horse.dead || horse.has(EATING);
        }
        horse.dead && self.carrying && horse.saddled || horse.has(EATING) || horse.has(STANDING)
    }

    fn ambient_stand_interval(&self) -> i32 {
        AMBIENT_INTERVAL
    }

    fn stand_if_possible(&mut self) {
        let horse = self.horse_mut();
        if !horse.breed.rears() {
            return;
        }
        horse.set(EATING, false);
        horse.set(STANDING, true);
        horse.steed.stand_counter = STAND_TICKS;
    }

    fn play_ambient_stand_sound(&mut self) {
        if let Some(sound) = self.horse().breed.voice(self.baby, Voice::Ambient, self.me.eye_in_water) {
            self.horse_sound(sound, STAND_VOLUME, STAND_PITCH);
        }
    }
}

fn can_parent(entity: &crate::game::entities::entity::Entity) -> bool {
    let Some(mob) = super::super::state(entity) else {
        return false;
    };
    let in_love = mob.kind.animal().is_some_and(super::super::ageable::Animal::is_in_love);
    let healthy = super::super::living::health(&entity.data) >= mob.living.max_health();
    entity.passengers.is_empty() && entity.vehicle.is_none() && super::is_tamed(entity) && !mob.baby() && healthy && in_love
}

pub fn can_mate(ctx: &MobCtx<'_>, partner: i32) -> Option<bool> {
    let horse = ctx.steed.as_ref()?;
    let breed = super::Breed::of_type(ctx.kind)?;
    let Some(mate) = ctx.store.get(partner).filter(|_| partner != ctx.id) else {
        return Some(false);
    };
    let mates = super::equine(mate).is_some_and(|other| breed.mates_with(other.breed));
    let healthy = super::super::living::health(ctx.data) >= ctx.me.living.max_health();
    let in_love = ctx.animal.as_deref().is_some_and(super::super::ageable::Animal::is_in_love);
    let parent = !ctx.carrying && !ctx.passenger && (breed.always_tame() || horse.has(TAME)) && !ctx.baby && healthy && in_love;
    Some(mates && parent && can_parent(mate))
}

pub fn shares_partners(kind: usize, entity: &crate::game::entities::entity::Entity) -> bool {
    let other = super::equine(entity).map(|equine| equine.breed);
    match super::Breed::of_type(kind) {
        Some(Breed::Llama) => other.is_some_and(Breed::llama),
        Some(Breed::TraderLlama | Breed::Camel | Breed::CamelHusk) | None => false,
        Some(_) => other.is_some(),
    }
}
