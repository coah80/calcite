use calcite_data::entity_type_id;

use super::entity::Behavior;
use super::mob::{self, MobKind};
use super::projectile::shoot;
use super::{create_entity, leash};
use crate::game::Game;

const LLAMA_SPIT: &str = "minecraft:llama_spit";
const TARGET_HEIGHT_SHARE: f64 = 0.333_333_333_333_333_3;
const LIFT_PER_DISTANCE: f32 = 0.2;
const SPIT_VELOCITY: f32 = 1.5;
const UNCERTAINTY: f32 = 10.0;

impl Game {
    pub(super) fn llama_spit(&mut self, level: usize, llama: i32, spit: &mob::equine::Spit) {
        let Some(uuid) = self.entities[level].get(llama).map(|entity| entity.uuid) else {
            return;
        };
        let (position, origin) = (spit.from, spit.origin);
        let Some((target, height)) = self.target_body(level, spit.target) else {
            return;
        };
        let Some(mut projectile) = entity_type_id(LLAMA_SPIT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        projectile.body.position = origin;
        if let Behavior::Projectile(state) = &mut projectile.behavior {
            state.owner = Some(uuid);
            state.owner_id = Some(llama);
        }
        let xd = target[0] - position[0];
        let yd = target[1] + f64::from(height) * TARGET_HEIGHT_SHARE - origin[1];
        let zd = target[2] - position[2];
        let lift = (xd * xd + zd * zd).sqrt() * f64::from(LIFT_PER_DISTANCE);
        shoot(&mut projectile, [xd, yd + lift, zd], SPIT_VELOCITY, UNCERTAINTY);
        self.spawn_entity(level, projectile);
    }

    pub(super) fn set_caravan_tail(&mut self, level: usize, head: i32, tail: Option<i32>) {
        if let Some(entity) = self.entities[level].get_mut(head)
            && let Behavior::Mob(mob) = &mut entity.behavior
            && let MobKind::Equine(equine) = &mut mob.kind
        {
            equine.pack.caravan_tail = tail;
        }
    }

    pub(in crate::game) fn spawn_trader_llama(&mut self, level: usize, trader: i32, pos: [i32; 3]) -> Option<i32> {
        let kind = entity_type_id(mob::equine::TRADER_LLAMA)?;
        let id = self.shared.next_entity_id();
        let llama = crate::game::spawn_eggs::create_at(kind, (pos, false, false), (&mut self.shared.world, level, id), mob::SpawnReason::Event)?;
        self.spawn_sounding(level, llama, None, "NATURAL");
        self.leash_to(level, id, trader);
        Some(id)
    }

    pub(super) fn trader_holds_llama(&self, level: usize, llama: i32) -> bool {
        let store = &self.entities[level];
        let Some(entity) = store.get(llama).filter(|entity| entity.definition().name == mob::equine::TRADER_LLAMA) else {
            return false;
        };
        let holder = entity.leash.as_ref().and_then(leash::Leash::holder).and_then(|id| store.get(id));
        holder.is_some_and(mob::equine::is_wandering_trader)
    }
}
