use calcite_data::game_rule_ids::{ENTITY_DROPS, TNT_EXPLODES};
use calcite_protocol::play::EntityValue;

use super::{DAMAGE, HURT_DIR, HURT_TIME, damage};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::minecart;
use crate::game::entities::tick::Effect;
use crate::game::entities::{ENTITY_DAMAGE, ENTITY_DIE, attributed_event, game_event};
use crate::game::play::DamageSource;

const HURT_DAMAGE: f32 = 10.0;
const HURT_TICKS: i32 = 10;
const BREAKING_DAMAGE: f32 = 40.0;

pub struct VehicleHurt {
    pub entity_drops: bool,
    pub tnt_explodes: bool,
}

impl VehicleHurt {
    pub fn of(rules: &calcite_world::GameRules) -> VehicleHurt {
        VehicleHurt { entity_drops: rules.boolean(ENTITY_DROPS), tnt_explodes: rules.boolean(TNT_EXPLODES) }
    }
}

pub fn breaks(entity: &Entity, source: &DamageSource, amount: f32) -> bool {
    source.is_creative_player() || damage(&entity.data) + amount * HURT_DAMAGE > BREAKING_DAMAGE || minecart::ignites_tnt(entity, source)
}

pub fn environmental_hit(entity: &mut Entity, source: &DamageSource, amount: f32, world: &crate::world::World, level: usize, effects: &mut Vec<Effect>) -> bool {
    let hooks = &world.levels[level].plugin_events.smp;
    if hooks.damage || hooks.destroy {
        let source = source.clone();
        effects.push(Effect::Smp(Box::new(move |game, level, id| { game.hurt_vehicle(level, id, &source, amount); })));
        return false;
    }
    hurt(entity, source, amount, &VehicleHurt::of(&world.rules), effects)
}

pub fn hurt(entity: &mut Entity, source: &DamageSource, amount: f32, rules: &VehicleHurt, effects: &mut Vec<Effect>) -> bool {
    minecart::ignite_by_arrow(entity, source, rules, effects);
    if entity.removed {
        return true;
    }
    if entity.invulnerable_to_base(source) {
        return false;
    }
    let direction = entity.data.int(HURT_DIR);
    entity.data.set(HURT_DIR, EntityValue::Int(-direction));
    entity.data.set(HURT_TIME, EntityValue::Int(HURT_TICKS));
    entity.sync_velocity = true;
    let total = damage(&entity.data) + amount * HURT_DAMAGE;
    entity.data.set(DAMAGE, EntityValue::Float(total));
    effects.push(attributed_event(entity, ENTITY_DAMAGE, source));
    let creative = source.is_creative_player();
    if (creative || total <= BREAKING_DAMAGE) && !minecart::ignites_tnt(entity, source) {
        if creative {
            effects.push(Effect::Discard);
        }
        return true;
    }
    destroy_by(entity, source, rules, effects);
    true
}

fn destroy_by(entity: &mut Entity, source: &DamageSource, rules: &VehicleHurt, effects: &mut Vec<Effect>) {
    if !matches!(entity.behavior, Behavior::Minecart(_)) {
        let item = entity.definition().name;
        destroy(entity, item, rules, effects);
    } else if !minecart::fuse_on_destroy(entity, source, rules, effects) {
        let item = minecart::drop_item(entity);
        destroy(entity, item, rules, effects);
    }
    if super::cargo(entity).is_some() && let Some(player) = source.direct.as_ref().filter(|direct| direct.player) {
        effects.push(Effect::AngerPiglins(player.uuid));
    }
}

pub fn destroy(entity: &mut Entity, item: &str, rules: &VehicleHurt, effects: &mut Vec<Effect>) {
    effects.push(Effect::Discard);
    effects.push(game_event(entity, ENTITY_DIE));
    if rules.entity_drops {
        effects.push(Effect::Drop(entity.named_item(item)));
    }
}

