use calcite_data::GameEvent;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_items::ItemStack;

use super::Game;
use super::entities::leash::{self, alive, can_be_leashed, within_snap};
use super::entities::mob::{self, Held, Swing, held_is};
use super::entities::{ENTITY_DIE, Effect, Heard, killed_event, knot_pos, knot_position, knot_size, knot_untied};
use super::play::DamageSource;
use super::play::LeashBind;
use crate::messages::ConnectionId;
use crate::world::game_events::{Context, Source};
use super::play::body::Footstep;
use super::sounds::{NEUTRAL, PLAYERS, sound_id};

const LEAD: &str = "minecraft:lead";
const SHEARS: &str = "minecraft:shears";
const TIED_SOUND: &str = "minecraft:item.lead.tied";
const UNTIED_SOUND: &str = "minecraft:item.lead.untied";
const SNIP_SOUND: &str = "minecraft:item.shears.snip";
const BREAK_SOUND: &str = "minecraft:item.lead.break";
const SHEAR_EVENT: &str = "minecraft:shear";
const ACTION_EVENT: &str = "minecraft:entity_action";
const INTERACT_EVENT: &str = "minecraft:entity_interact";
const ATTACH_EVENT: &str = "minecraft:block_attach";

pub struct Leasher<'a> {
    pub id: i32,
    pub held: &'a ItemStack,
    pub off: bool,
    pub secondary: bool,
    pub infinite: bool,
}

pub struct LeashUse {
    pub swing: Swing,
    pub held: Held,
}

impl Game {
    pub(super) fn leash_interact(&mut self, level: usize, target: i32, leasher: &Leasher) -> Option<LeashUse> {
        self.leash_cut(level, target, leasher).or_else(|| self.leash_tie(level, target, leasher))
    }

    pub(super) fn leash_cut(&mut self, level: usize, target: i32, leasher: &Leasher) -> Option<LeashUse> {
        if leasher.secondary && self.transfers_leashes(level, target) && self.pass_leashes(level, target, leasher.id, leasher.off) {
            if let Some(block) = self.entities[level].get(target).map(|entity| entity.body.block_position()) {
                self.leash_event(level, ACTION_EVENT, block.map(|axis| f64::from(axis) + 0.5), Some(leasher.id));
            }
            self.entity_sound(level, target, TIED_SOUND);
            return Some(LeashUse { swing: Swing::Server, held: Held::Free });
        }
        if held_is(leasher.held, SHEARS) && self.shear_off_leashes(level, target, Some((leasher.id, leasher.off))) {
            return Some(LeashUse { swing: Swing::Predicted, held: Held::Worn });
        }
        None
    }

    pub(super) fn leash_tie(&mut self, level: usize, target: i32, leasher: &Leasher) -> Option<LeashUse> {
        let entity = self.entities[level].get(target)?;
        if !alive(entity) {
            return None;
        }
        let entity_position = entity.body.position;
        if leash::leashed_to(entity, leasher.id) {
            if self.cancel_leash(level, leasher.id, target, None, leasher.off) { return Some(LeashUse { swing: Swing::Silent, held: Held::Kept }); }
            self.drop_leash(level, target, true, !leasher.infinite);
            let position = entity_position;
            self.leash_event(level, INTERACT_EVENT, position, Some(leasher.id));
            self.entity_sound(level, target, UNTIED_SOUND);
            return Some(LeashUse { swing: Swing::Predicted, held: Held::Free });
        }
        let held_by_player = entity.leash.and_then(|leash| leash.holder()).is_some_and(|holder| self.is_player_entity(holder));
        if !held_is(leasher.held, LEAD) || held_by_player {
            return None;
        }
        let center = self.holder_center(level, leasher.id)?;
        if !within_snap(entity, center) || !can_be_leashed(entity, &self.entities[level], self.shared.world.levels[level].game_time()) {
            return None;
        }
        if self.cancel_leash(level, leasher.id, target, Some(leasher.id), leasher.off) { return Some(LeashUse { swing: Swing::Silent, held: Held::Kept }); }
        self.drop_leash(level, target, true, true);
        self.leash_to(level, target, leasher.id);
        self.entity_sound(level, target, TIED_SOUND);
        Some(LeashUse { swing: Swing::Server, held: Held::Consumed })
    }

    pub(super) fn knot_interact(&mut self, level: usize, knot: i32, leasher: &Leasher) -> Option<LeashUse> {
        if held_is(leasher.held, SHEARS) && self.shear_off_leashes(level, knot, Some((leasher.id, leasher.off))) {
            return Some(LeashUse { swing: Swing::Predicted, held: Held::Worn });
        }
        let knot_entity = self.entities[level].get(knot)?;
        let knot_center = knot_entity.bounding_box().center();
        let knot_position = knot_entity.body.position;
        let tied = super::entities::knot_tied(knot_entity);
        let player_center = self.holder_center(level, leasher.id)?;
        let mut attached = false;
        for id in self.leashed_to(level, leasher.id, player_center) {
            if self.may_attach(level, id, knot, knot_center) {
                if self.cancel_leash(level, leasher.id, id, Some(knot), leasher.off) { continue; }
                self.leash_to(level, id, knot);
                attached = true;
            }
        }
        let mut taken = false;
        if !attached && !leasher.secondary {
            for id in self.leashed_to(level, knot, knot_center) {
                if self.may_attach(level, id, leasher.id, player_center) {
                    if self.cancel_leash(level, leasher.id, id, Some(leasher.id), leasher.off) { continue; }
                    self.leash_to(level, id, leasher.id);
                    taken = true;
                }
            }
        }
        if !attached && !taken {
            return None;
        }
        self.leash_event(level, ATTACH_EVENT, knot_position, Some(leasher.id));
        self.play_knot_sound(level, tied);
        Some(LeashUse { swing: Swing::Predicted, held: Held::Kept })
    }

    pub(super) fn shear_off_leashes(&mut self, level: usize, holder: i32, actor: Option<(i32, bool)>) -> bool {
        let shearer = actor.map(|(id, _)| id);
        let Some((center, block, source)) = self.shear_spot(level, holder, shearer.is_some()) else {
            return false;
        };
        let leashed = self.leashed_to(level, holder, center);
        let mut dropped = false;
        for id in std::iter::once(holder).chain(leashed) {
            if let Some((actor, off)) = actor && self.entities[level].get(id).is_some_and(|e| e.leash.is_some()) && self.cancel_leash(level, actor, id, None, off) { continue; }
            dropped |= self.drop_leash(level, id, true, true);
        }
        if dropped {
            if let Some(at) = self.position_of(level, holder) {
                self.leash_event(level, SHEAR_EVENT, at, shearer);
            }
            let position = block.map(|axis| f64::from(axis) + 0.5);
            self.play_footstep(level, &Footstep { sound: sound_id(SNIP_SOUND).into(), volume: 1.0, pitch: 1.0, position }, source, None);
        }
        dropped
    }

    pub(in crate::game) fn drop_player_leashes(&mut self, connection: ConnectionId) {
        let Some(player) = self.player(connection) else {
            return;
        };
        let (level, holder, position) = (player.level_index(), player.entity_id(), player.position());
        let source = player.vibration_source();
        let leashed = self.leashed_to(level, holder, player.bounding_box(&self.shared).center());
        if leashed.is_empty() {
            return;
        }
        for id in leashed {
            self.drop_leash(level, id, true, true);
        }
        self.shared.world.levels[level].game_event(GameEvent::named(SHEAR_EVENT), position, Context::of(Some(source), None));
        let sound = Footstep { sound: sound_id(BREAK_SOUND).into(), volume: 1.0, pitch: 1.0, position };
        self.play_heard(level, holder, &Heard { sound, source: NEUTRAL, entity: true, except: None });
    }

    fn shear_spot(&self, level: usize, holder: i32, by_player: bool) -> Option<([f64; 3], [i32; 3], i32)> {
        if let Some(entity) = self.entities[level].get(holder) {
            let source = if by_player { PLAYERS } else { mob::state(entity).map_or(NEUTRAL, |mob| mob.sound_source()) };
            return Some((entity.bounding_box().center(), entity.body.block_position(), source));
        }
        let (_, player) = self.in_game().find(|(_, player)| player.level_index() == level && player.entity_id() == holder)?;
        let block = player.position().map(|axis| axis.floor() as i32);
        Some((player.bounding_box(&self.shared).center(), block, PLAYERS))
    }

    pub(super) fn attack_knot(&mut self, origin: ConnectionId, level: usize, knot: i32) -> bool {
        let Some(entity) = self.entities[level].get(knot) else {
            return true;
        };
        let Some(pos) = knot_pos(entity) else {
            return true;
        };
        let Some(player) = self.player(origin) else {
            return true;
        };
        let creative = player.has_infinite_materials();
        let attacker = player.uuid();
        if !player.may_interact(&self.shared, pos) {
            return true;
        }
        if entity.removed || entity.invulnerable && !creative {
            return false;
        }
        let untied = knot_untied(entity);
        let killed = Source { last_damager: Some(attacker), ..super::entities::vibration_source(entity) };
        let died = Effect::GameEvent(GameEvent::named(ENTITY_DIE), entity.body.position, Context::of(Some(killed), None));
        let position = entity.body.position;
        self.apply_entity_effects(level, knot, position, vec![died]);
        self.discard_entity(level, knot);
        self.play_knot_sound(level, untied);
        true
    }

    pub(in crate::game) fn hurt_knot(&mut self, level: usize, knot: i32, source: &DamageSource) -> Option<bool> {
        let entity = self.entities[level].get(knot)?;
        knot_pos(entity)?;
        let griefing = self.shared.world.rules.boolean(MOB_GRIEFING);
        if entity.invulnerable_to_base(source) || !griefing && source.causing.as_ref().is_some_and(|culprit| culprit.mob) {
            return Some(false);
        }
        if entity.removed {
            return Some(true);
        }
        let untied = knot_untied(entity);
        let died = killed_event(entity, source);
        let position = entity.body.position;
        self.apply_entity_effects(level, knot, position, vec![died]);
        self.discard_entity(level, knot);
        self.play_knot_sound(level, untied);
        Some(true)
    }

    pub(super) fn plan_leash_bind(&self, level: usize, origin: ConnectionId, pos: [i32; 3]) -> LeashBind {
        let Some(player) = self.player(origin).map(|player| player.entity_id()) else {
            return LeashBind::default();
        };
        let existing = self.knot_at(level, pos);
        let knot_center = match existing {
            Some(knot) => self.entities[level].get(knot).map_or([0.0; 3], |entity| entity.bounding_box().center()),
            None => knot_size().area(knot_position(pos)).center(),
        };
        let fence_center = pos.map(|axis| f64::from(axis) + 0.5);
        let leashed = self.leashed_to(level, player, fence_center);
        let binds = leashed.iter().any(|&id| self.may_attach(level, id, i32::MIN, knot_center));
        LeashBind { binds, discards_knot: !binds && !leashed.is_empty() && existing.is_none(), bound: None, tail: None }
    }

    pub(super) fn bind_to_fence(&mut self, level: usize, origin: ConnectionId, pos: [i32; 3], off: bool) {
        let Some(player) = self.player(origin).map(|player| player.entity_id()) else {
            return;
        };
        let fence_center = pos.map(|axis| f64::from(axis) + 0.5);
        let leashed = self.leashed_to(level, player, fence_center);
        let knot = self.get_or_create_knot(level, pos);
        let Some(knot_entity) = self.entities[level].get(knot) else {
            return;
        };
        let knot_center = knot_entity.bounding_box().center();
        let tied = super::entities::knot_tied(knot_entity);
        let mut bound = false;
        for id in leashed {
            if self.may_attach(level, id, knot, knot_center) {
                if self.cancel_leash(level, player, id, Some(knot), off) { continue; }
                self.leash_to(level, id, knot);
                bound = true;
            }
        }
        self.play_knot_sound(level, tied);
        if bound {
            self.leash_event(level, ATTACH_EVENT, fence_center, Some(player));
        }
    }

    fn leash_event(&mut self, level: usize, event: &str, position: [f64; 3], player: Option<i32>) {
        let source = player.and_then(|id| {
            self.in_game().find(|(_, player)| player.level_index() == level && player.entity_id() == id).map(|(_, player)| player.vibration_source())
        });
        self.shared.world.levels[level].game_event(GameEvent::named(event), position, Context::of(source, None));
    }

    fn position_of(&self, level: usize, id: i32) -> Option<[f64; 3]> {
        if let Some(entity) = self.entities[level].get(id) {
            return Some(entity.body.position);
        }
        self.in_game().find(|(_, player)| player.level_index() == level && player.entity_id() == id).map(|(_, player)| player.position())
    }

    fn transfers_leashes(&self, level: usize, target: i32) -> bool {
        let game_time = self.shared.world.levels[level].game_time();
        self.entities[level]
            .get(target)
            .is_some_and(|entity| can_be_leashed(entity, &self.entities[level], game_time) && alive(entity) && !mob::state(entity).is_some_and(|mob| mob.baby()))
    }

    fn pass_leashes(&mut self, level: usize, target: i32, player: i32, off: bool) -> bool {
        let Some(center) = self.entities[level].get(target).map(|entity| entity.bounding_box().center()) else {
            return false;
        };
        let mut any = false;
        for id in self.leashed_to(level, player, center) {
            if self.may_attach(level, id, target, center) {
                if self.cancel_leash(level, player, id, Some(target), off) { continue; }
                self.leash_to(level, id, target);
                any = true;
            }
        }
        any
    }

    fn may_attach(&self, level: usize, id: i32, holder: i32, holder_center: [f64; 3]) -> bool {
        let game_time = self.shared.world.levels[level].game_time();
        id != holder && self.entities[level].get(id).is_some_and(|entity| within_snap(entity, holder_center) && can_be_leashed(entity, &self.entities[level], game_time))
    }

    pub(in crate::game) fn entity_sound(&mut self, level: usize, id: i32, name: &str) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        if entity.silent() {
            return;
        }
        let source = mob::state(entity).map_or(NEUTRAL, |mob| mob.sound_source());
        let step = Footstep { sound: sound_id(name).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
        let position = step.position;
        self.apply_entity_effects(level, id, position, vec![Effect::Sound(step, source)]);
    }

    fn play_knot_sound(&mut self, level: usize, sound: Option<Effect>) {
        if let Some(Effect::Sound(step, source)) = sound {
            self.play_footstep(level, &step, source, None);
        }
    }

    fn is_player_entity(&self, id: i32) -> bool {
        self.in_game().any(|(_, player)| player.entity_id() == id)
    }
}
