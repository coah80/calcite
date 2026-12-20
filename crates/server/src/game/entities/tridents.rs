use calcite_data::damage_type_ids::TRIDENT;

use super::arrow;
use super::projectile::deflect_back;
use super::data::SILENT;
use super::members::Member;
use super::projectile::Struck as Strike;
use super::tick::Effect;
use crate::game::Game;
use crate::game::enchanted::{DAMAGE, weapon_reads_loot};
use crate::game::enchanted_hits::Weapon;
use crate::game::explosion::Source;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;

const BASE_DAMAGE: f32 = 8.0;
const HIT_SOUND: &str = "minecraft:item.trident.hit";
const NEUTRAL: i32 = 6;
const BOUNCE: [f64; 3] = [0.02, 0.2, 0.02];

impl Game {
    pub(super) fn strike_with_trident(&mut self, level: usize, id: i32, strike: &Strike<Member>) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let state = arrow::state_of(entity);
        let owner = state.owner;
        let weapon = state.item.clone();
        let fired_from = state.weapon.clone();
        let knockback = state.knockback;
        let motion = [entity.body.delta[0], entity.body.delta[2]];
        let burning = (entity.fire_ticks > 0).then_some(entity.body.delta);
        arrow::state(entity).dealt_damage = true;
        let direct = Source::of(entity);
        let mut source = DamageSource::of(TRIDENT.get());
        source.direct = Some(self.source_culprit(&direct));
        source.causing = owner.and_then(|owner| self.culprit_of(level, owner)).or_else(|| source.direct.clone());
        source.projectile_motion = Some(motion);
        source.burning_arrow = burning;
        let reads = weapon_reads_loot(&weapon, &[DAMAGE]);
        let damage = self.with_struck(level, strike.target, (&source, reads), |struck, random| struck.weapon_value(random, (&weapon, DAMAGE), BASE_DAMAGE));
        let hurt = self.hurt_member(level, strike.target, &source, damage.unwrap_or(BASE_DAMAGE));
        if hurt {
            self.post_attack_with_item(level, strike.target, &source, Some(Weapon::Fired(&weapon, id)), true);
            self.knock_back_by_arrow(level, strike.target, motion, knockback, (&source, fired_from.as_ref()));
        }
        if !self.receives_side_effects(level, strike.target, hurt) {
            return;
        }
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let mut effects = Vec::new();
        if !entity.data.boolean(SILENT) {
            effects.push(Effect::Sound(Footstep { sound: sound_id(HIT_SOUND).into(), volume: 1.0, pitch: 1.0, position: entity.body.position }, NEUTRAL));
        }
        deflect_back(entity, BOUNCE);
        let position = entity.body.position;
        self.apply_entity_effects(level, id, position, effects);
    }
}
