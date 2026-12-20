use calcite_data::damage_type_ids::{MAGIC, WITHER_SKULL};
use calcite_data::effect_ids::WITHER;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{Block, entity_type_id};
use calcite_items::ItemStack;
use calcite_java::uuid::uuid_to_string;

use super::data::SILENT;
use super::flying::{SkullBite, alive};
use super::item::LIFETIME;
use super::members::Member;
use super::mob::{self, Aim, SkullShot, WitherBreak};
use super::{Behavior, default_stack};
use crate::game::Game;
use crate::game::block_drops::{PICKUP_DELAY, item_entity};
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::{DamageSource, EffectInstance};
use crate::world::blocks::UPDATE_ALL;
use crate::world::explosion::Calculator;
use crate::world::interaction::can_survive;

const WITHER_SKULL_ENTITY: &str = "minecraft:wither_skull";
const WITHER_ROSE: &str = "minecraft:wither_rose";
const SPAWN_BLAST_RADIUS: f32 = 7.0;
const TARGET_EYE_SHARE: f64 = 0.5;
const OWNED_BITE: f32 = 8.0;
const UNOWNED_BITE: f32 = 5.0;
const KILL_HEAL: f32 = 5.0;
const NORMAL: u8 = 2;
const HARD: u8 = 3;
const NORMAL_WITHER_SECONDS: i32 = 10;
const HARD_WITHER_SECONDS: i32 = 40;
const TICKS_PER_SECOND: i32 = 20;
const WITHER_AMPLIFIER: i32 = 1;

impl Game {
    pub(in crate::game) fn spawn_lasting_at_location(&mut self, level: usize, stack: ItemStack, position: [f64; 3]) {
        if !super::drop::spawnable(&stack) {
            return;
        }
        if let Some(mut entity) = item_entity(&self.shared, position, None, stack, PICKUP_DELAY) {
            if let Behavior::Item(item) = &mut entity.behavior {
                item.age = -LIFETIME;
            }
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn refresh_boss_name(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let scoreboard = &self.scoreboard;
        if let Some(packet) = mob::refresh_boss_name(entity, |uuid| scoreboard.team_of(&uuid_to_string(uuid))) {
            self.send_to_entity_trackers(level, id, &packet);
        }
    }

    pub(in crate::game) fn resolve_boss_name(&self, entity: &mut super::Entity) {
        mob::refresh_boss_name(entity, |uuid| self.scoreboard.team_of(&uuid_to_string(uuid)));
    }

    pub(in crate::game) fn wither_blast(&mut self, level: usize, id: i32, center: [f64; 3]) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let explosion = Explosion {
            center,
            radius: SPAWN_BLAST_RADIUS,
            fire: false,
            interaction: Interaction::Mob,
            calculator: Calculator::Default,
            source: Some(Source::of(entity)),
            owner: Some(entity.uuid),
            silent: entity.data.boolean(SILENT),
            damage: None,
            wind: None,
            shaped: None,
        };
        self.explode(level, explosion);
    }

    fn aimed_at(&self, level: usize, aim: &Aim) -> Option<[f64; 3]> {
        let target = match *aim {
            Aim::Point(point) => return Some(point),
            Aim::Entity(target) => target,
        };
        if let Some(connection) = self.entities[level].player_connection(target) {
            let player = self.player(connection)?;
            let [x, y, z] = player.position();
            return Some([x, y + player.eye_height(&self.shared) * TARGET_EYE_SHARE, z]);
        }
        let entity = self.entities[level].get(target)?;
        let [x, y, z] = entity.body.position;
        Some([x, y + f64::from(entity.size().eye_height) * TARGET_EYE_SHARE, z])
    }

    pub(in crate::game) fn shoot_wither_skull(&mut self, level: usize, id: i32, shot: &SkullShot) {
        let (Some(target), Some(kind)) = (self.aimed_at(level, &shot.aim), entity_type_id(WITHER_SKULL_ENTITY)) else {
            return;
        };
        let raw: [f64; 3] = std::array::from_fn(|axis| target[axis] - shot.position[axis]);
        let fireball = mob::Fireball {
            kind,
            position: shot.position,
            direction: mob::normalize_direction(raw),
            rotation: shot.rotation,
            explosion_power: None,
            dangerous: shot.dangerous,
        };
        self.mob_fireball(level, id, &fireball);
    }

    pub(in crate::game) fn wither_break_blocks(&mut self, level: usize, id: i32, area: &WitherBreak) {
        let Some((source, silent)) = self.entities[level].get(id).map(|wither| (super::vibration_source(wither), wither.silent())) else {
            return;
        };
        let mut destroyed = false;
        for z in area.min[2]..=area.max[2] {
            for y in area.min[1]..=area.max[1] {
                for x in area.min[0]..=area.max[0] {
                    let pos = [x, y, z];
                    if crate::world::wither_breaking::wither_can_destroy(self.shared.world.levels[level].block(pos))
                        && !self.cancel_entity_change(level, id, pos, calcite_data::BlockState::AIR) {
                        destroyed |= self.shared.world.levels[level].destroy_block_by(pos, source, None);
                    }
                }
            }
        }
        if destroyed && !silent {
            self.shared.world.levels[level].level_event(crate::world::wither_breaking::BREAK_EVENT, area.event, 0);
        }
        self.send_level_events(level);
    }

    pub(in crate::game) fn create_wither_rose(&mut self, level: usize, position: [f64; 3]) {
        let rose = Block::from_name(WITHER_ROSE).expect("vanilla has wither roses").default_state();
        let pos = position.map(|axis| axis.floor() as i32);
        let world = &mut self.shared.world.levels[level];
        let planted = self.shared.world.rules.boolean(MOB_GRIEFING) && world.block(pos).is_air() && can_survive(world, rose, pos).unwrap_or(false);
        if planted {
            world.set_block(pos, rose, UPDATE_ALL);
            self.send_level_events(level);
            return;
        }
        if let Some(stack) = default_stack(WITHER_ROSE) {
            self.spawn_loose(level, stack, position);
        }
    }

    fn member_alive(&self, level: usize, member: Member) -> bool {
        match member {
            Member::Player(connection) => self.player(connection).is_some_and(|player| player.alive()),
            Member::Entity(id) => self.entities[level].get(id).is_some_and(alive),
        }
    }

    fn living_member_id(&self, level: usize, member: Member) -> Option<i32> {
        match member {
            Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
            Member::Entity(id) => self.entities[level].get(id).filter(|entity| mob::state(entity).is_some()).map(|entity| entity.id),
        }
    }

    fn heal_member(&mut self, level: usize, id: i32, amount: f32) {
        match self.entities[level].player_connection(id) {
            Some(connection) => {
                self.player_suffers(connection, |player, _| player.heal(amount));
            }
            None => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    mob::heal(entity, amount);
                }
            }
        }
    }

    pub(in crate::game) fn wither_skull_bite(&mut self, level: usize, skull: i32, bite: &SkullBite) {
        let Some(direct) = self.entities[level].get(skull).map(Source::of) else {
            return;
        };
        let owner = bite.owner.and_then(|owner| self.culprit_of(level, owner)).filter(|owner| owner.living());
        let (source, amount) = match &owner {
            Some(owner) => {
                let mut source = DamageSource::of(WITHER_SKULL.get());
                source.causing = Some(owner.clone());
                source.direct = Some(self.source_culprit(&direct));
                source.projectile_motion = Some(bite.motion);
                (source, OWNED_BITE)
            }
            None => (DamageSource::of(MAGIC.get()), UNOWNED_BITE),
        };
        let hurt = self.hurt_member(level, bite.target, &source, amount);
        if !hurt {
            return;
        }
        if let Some(owner) = &owner {
            if self.member_alive(level, bite.target) {
                self.post_attack_effects(level, bite.target, &source);
            } else {
                self.heal_member(level, owner.entity_id, KILL_HEAL);
            }
        }
        let seconds = match self.shared.world.difficulty {
            NORMAL => NORMAL_WITHER_SECONDS,
            HARD => HARD_WITHER_SECONDS,
            _ => 0,
        };
        let Some(target) = self.living_member_id(level, bite.target).filter(|_| seconds > 0) else {
            return;
        };
        let effect_source = owner.map_or(skull, |owner| owner.entity_id);
        self.afflict(level, effect_source, target, EffectInstance::new(WITHER, TICKS_PER_SECOND * seconds, WITHER_AMPLIFIER, false, true));
    }
}
