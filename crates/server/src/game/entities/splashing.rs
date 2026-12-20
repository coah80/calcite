use calcite_data::Direction;
use calcite_data::damage_type_ids::INDIRECT_MAGIC;
use calcite_data::{entity_type_id, mob_effects};

use super::Behavior;
use super::members::Member;
use super::mob;
use super::projectile::{Splash, box_distance_squared, splash_area, splash_scale, splashed, within_splash};
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::explosion::Source;
use crate::game::play::{DamageSource, EffectInstance};
use crate::physics::Aabb;
use crate::world::candles::is_lit_candle;
use crate::world::interaction::{has_tag, is_lit_campfire};

const FIRE: &str = "minecraft:fire";
const PLAYER: &str = "minecraft:player";
const DESTROY_LIMIT: i32 = 512;
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

pub(super) struct Splashed {
    pub member: Member,
    pub kind: usize,
    pub area: Aabb,
    pub position: [f64; 3],
}

impl Game {
    pub(in crate::game) fn splash_potion(&mut self, level: usize, potion: i32, splash: &Splash, struck: Option<Member>) {
        let owner = match self.entities[level].get(potion).map(|entity| &entity.behavior) {
            Some(Behavior::Projectile(projectile)) => projectile.owner,
            _ => None,
        };
        let mut affected = None;
        if !splash.lingering && self.listens_for(calcite_plugins::world_events::SPLASH) {
            let Some(uuid) = self.entities[level].get(potion).map(|e| e.uuid) else { return };
            let mut targets = self.splashed(level, &splash_area(&splash.area)).into_iter().filter_map(|target| {
                let distance = box_distance_squared(&splash.area, &target.area.inflate([f64::from(splash.margin); 3]));
                if !within_splash(distance) { return None; }
                let scale = if Some(target.member) == struck { 1.0 } else { splash_scale(distance) };
                Some((self.member_uuid(level, target.member)?, scale))
            }).collect::<Vec<_>>();
            let hit = struck.and_then(|member| self.member_uuid(level, member));
            let block = splash.douse.map(|(pos, direction)| (pos, direction.offset()));
            if self.with_plugins(|vm, game| vm.splash_event(game, uuid, level, hit, block, &mut targets)) { return; }
            affected = Some(targets);
        }
        if let Some((pos, direction)) = splash.douse.filter(|_| splash.brew.douses_fire) {
            self.douse(level, direction.relative(pos), direction, owner);
        }
        self.soak(level, potion, splash, owner, affected.as_deref());
        if splash.brew.effects.is_empty() {
            return;
        }
        if splash.lingering {
            self.spawn_cloud(level, potion, splash, (owner, struck));
            return;
        }
        let effect_source = self.effect_source(level, potion, owner);
        let apply = |game: &mut Game, member: Member, position: [f64; 3], scale: f64| {
            let source = game.effect_damage(level, potion, owner, Some([position[0] - splash.center[0], position[2] - splash.center[2]]));
            for effect in &splash.brew.effects {
                if mob_effects()[effect.effect].instantaneous {
                    game.apply_instant(level, member, effect, scale, &source);
                } else if let Some(instance) = splashed(effect, scale, splash.duration_scale) {
                    game.add_member_effect(level, member, instance, Some(effect_source));
                }
            }
        };
        if let Some(targets) = affected {
            for (uuid, scale) in targets {
                let Some(member) = self.member_with_uuid(level, uuid) else { continue };
                let position = match member {
                    Member::Player(id) => self.player(id).filter(|p| p.level_index() == level).map(|p| p.position()),
                    Member::Entity(id) => self.entities[level].get(id).map(|e| e.body.position),
                };
                if let Some(position) = position { apply(self, member, position, scale); }
            }
        } else {
            for target in self.splashed(level, &splash_area(&splash.area)) {
                let distance = box_distance_squared(&splash.area, &target.area.inflate([f64::from(splash.margin); 3]));
                if within_splash(distance) { apply(self, target.member, target.position, splash_scale(distance)); }
            }
        }
    }

    fn douse(&mut self, level: usize, at: [i32; 3], direction: Direction, owner: Option<u128>) {
        let mut targets = vec![at, direction.opposite().relative(at)];
        targets.extend(HORIZONTAL.map(|side| side.relative(at)));
        let source = owner.and_then(|owner| self.source_of(level, owner));
        let world = &mut self.shared.world.levels[level];
        for pos in targets {
            let state = world.block(pos);
            if has_tag(state, FIRE) {
                world.destroy_block(pos, false, DESTROY_LIMIT);
            } else if is_lit_candle(state) {
                world.extinguish_candle(pos, state, None);
            } else if is_lit_campfire(state) {
                world.douse_campfire(pos, state, source);
            }
        }
        self.send_level_events(level);
    }

    pub(super) fn splashed(&self, level: usize, area: &Aabb) -> Vec<Splashed> {
        let player = entity_type_id(PLAYER).expect("vanilla has players");
        let mut found = Vec::new();
        for member in self.entities[level].members_near(area) {
            let target = match member {
                Member::Player(connection) => self
                    .player(connection)
                    .filter(|listener| !listener.is_spectator() && listener.is_alive())
                    .map(|listener| (player, listener.bounding_box(&self.shared), listener.position())),
                Member::Entity(id) => self
                    .entities[level]
                    .get(id)
                    .filter(|entity| !entity.removed && matches!(entity.behavior, Behavior::Mob(_)) && mob::affected_by_potions(entity))
                    .map(|entity| (entity.kind, entity.bounding_box(), entity.body.position)),
            };
            if let Some((kind, entity_area, position)) = target.filter(|(_, entity_area, _)| entity_area.intersects(area)) {
                found.push(Splashed { member, kind, area: entity_area, position });
            }
        }
        found
    }

    pub(super) fn effect_damage(&self, level: usize, direct: i32, owner: Option<u128>, direction: Option<[f64; 2]>) -> DamageSource {
        let mut source = DamageSource::of(INDIRECT_MAGIC.get());
        source.direct = self.entities[level].get(direct).map(|entity| self.source_culprit(&Source::of(entity)));
        source.causing = owner.and_then(|owner| self.culprit_in_any_level(level, owner));
        source.projectile_motion = direction;
        source
    }

    pub(super) fn apply_instant(&mut self, level: usize, member: Member, effect: &EffectInstance, scale: f64, source: &DamageSource) {
        let strength = (effect.amplifier, scale);
        match member {
            Member::Player(connection) => {
                let mut others = Vec::new();
                self.with_arena(connection, &mut others, |player, arena| player.apply_instant_effect(effect.effect, strength, source, arena));
                self.broadcast_from(connection, &others);
                self.flush_signals(connection);
            }
            Member::Entity(id) => {
                self.affect_mob(level, id, |entity, place, effects| mob::apply_instant_effect(entity, effect.effect, strength, source, place, effects));
            }
        }
    }

    pub(in crate::game) fn effect_source(&self, level: usize, projectile: i32, owner: Option<u128>) -> Target {
        owner.and_then(|owner| self.target_by_uuid(owner)).unwrap_or(Target::Entity(level, projectile))
    }

    pub(in crate::game) fn add_member_effect(&mut self, level: usize, member: Member, instance: EffectInstance, source: Option<Target>) {
        match member {
            Member::Player(connection) => {
                let facts = source.and_then(|source| self.loot_facts(source));
                let mut others = Vec::new();
                self.with_arena(connection, &mut others, |player, arena| player.add_effect_from(instance, facts.as_ref(), arena));
                self.broadcast_from(connection, &others);
                self.flush_signals(connection);
            }
            Member::Entity(id) => {
                self.affect_mob(level, id, |entity, _, effects| mob::add_effect(entity, instance, effects));
            }
        }
    }
}
