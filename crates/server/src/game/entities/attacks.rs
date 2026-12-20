use calcite_loot::EntityParams;
use calcite_data::{host_block, infested_block};
use crate::world::blocks::{UPDATE_ALL, UPDATE_LIMIT};
use calcite_data::attribute_ids::{ATTACK_KNOCKBACK, KNOCKBACK_RESISTANCE};
use calcite_data::damage_type_ids::{MOB_ATTACK, PLAYER_ATTACK};
use calcite_java::uuid::uuid_to_string;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::SimpleParticles;
use calcite_random::RandomSource;


use super::{Behavior, Member};
use super::effect::particle_id;
use super::mob::{self, Alert, MobAttack};
use crate::game::play::{Arena, EffectInstance, PlayListener};
use crate::messages::ConnectionId;
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::play::body::Footstep;
use crate::game::attacking::{attack_damage_type, swing_direction};
use crate::game::enchanted::{DAMAGE, WeaponKnockback, weapon_reads_loot};
use crate::game::enchanted_conditions::StruckVictim;
use crate::game::mace::{DENSITY, Smasher, can_smash, is_mace, smash_bonus};
use crate::game::play::{Culprit, DamageSource, Shoves, pushing};
use crate::game::sounds::sound_id;
use crate::world::destroy_event::destroyed_by;

const KNOCKBACK_SLOWDOWN: f64 = 0.6;
const BLOCKS: i32 = 4;
const LIFT: f32 = 0.4;
const PROGRESS_RANGE_SQUARED: f64 = 1024.0;
const DOOR_BROKEN_EVENT: i32 = 1021;
const EGG_BREAK_SOUND: &str = "minecraft:entity.turtle.egg_break";
const POOF: &str = "minecraft:poof";
const POOF_SPEED: f32 = 0.15;
const EGG_BREAK_VOLUME: f32 = 0.7;
const EGG_BREAK_PITCH: f32 = 0.9;
const EGG_BREAK_SPREAD: f32 = 0.2;

struct MobBlow {
    kind: usize,
    knockback: Option<f32>,
    smash: bool,
}

impl Game {
    pub(in crate::game) fn mob_culprit(&self, level: usize, id: i32) -> Option<Culprit> {
        let entity = self.entities[level].get(id)?;
        let team = self.entity_team(entity);
        Some(Culprit {
            aim: Some(entity.aim()),
            entity_id: entity.id,
            kind: entity.kind,
            uuid: entity.uuid,
            score_name: uuid_to_string(entity.uuid),
            name: entity.display_name(team),
            position: entity.body.position,
            creative: false,
            team: team.map(|team| team.name.clone()),
            held_name: Culprit::held_name(mob::main_hand(entity)),
            mob: true,
            living: true,
            player: false,
            may_build: true,
            weapon: mob::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand)).cloned(),
            worn_enchantments: mob::worn_value_enchantments(entity),
            loot_facts: None,
            drop_random: None,
            pierces: false,
            disables_blocking: mob::disables_blocking(entity),
            throws: mob::throw_power(entity),
            projectile_fire: None,
            tamer: self.tamer_of(entity),
        })
    }

    pub(super) fn mob_attack(&mut self, level: usize, attacker: i32, attack: &MobAttack) {
        if let Some(damage) = attack.laser {
            self.guardian_laser(level, attacker, attack, damage);
        }
        if let Some(backup) = attack.sting {
            return self.bee_sting(level, attacker, attack, backup);
        }
        let Some(mut culprit) = self.mob_culprit(level, attacker) else {
            return;
        };
        culprit.position = attack.position;
        let connection = self.entities[level].player_connection(attack.target);
        let blow = self.mob_blow(level, (attacker, &culprit), attack);
        let main_hand = culprit.weapon.clone();
        let source = DamageSource {
            kind: blow.kind,
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let victim = connection.map_or(Member::Entity(attack.target), Member::Player);
        let damage = self.mob_blow_damage(level, victim, (&source, main_hand.as_ref()), (&blow, attack));
        let weapon = blow.knockback.map(|base| WeaponKnockback { weapon: main_hand.as_ref(), base, bonus: 0.0 });
        let shoves = Shoves { push: None, weapon, direction: swing_direction(attack.yaw) };
        let hurt = match connection {
            Some(connection) => self.apply_player_hit(connection,&source,Some(damage),calcite_plugins::HitStyle::Normal,None,|player,arena,input|{
                let hurt = player.receive_hit(&source,input,arena);
                let shoves = match hurt {
                    true => shoves.resolve(&player.struck_victim((&source, arena), shoves.reads_loot()), player.random()),
                    false => Vec::new(),
                };
                for shove in shoves.iter().filter(|shove| shove.power > 0.0) {
                    player.shove(shove.power, shove.direction);
                }
                (hurt, pushing(&shoves))
            }),
            None => self.entity_hit(level,attack.target,&source,damage,calcite_plugins::HitStyle::Normal).and_then(|damage|self.affect_mob(level, attack.target, |entity, place, effects| {
                let hurt = mob::hurt(entity, &source, damage, place, effects);
                let shoves = match hurt {
                    true => shoves.resolve(&StruckVictim::of_entity(entity, &place.world.levels[level], &source, shoves.reads_loot()), &mut entity.random),
                    false => Vec::new(),
                };
                for shove in shoves.iter().filter(|shove| shove.power > 0.0) {
                    let (x, z) = shove.direction;
                    mob::knock_back(entity, &source, (f64::from(shove.power), x, z), (damage, shove.from_effect), effects);
                }
                (hurt, pushing(&shoves))
            })),
        };
        let Some((true, pushes)) = hurt else {
            if !attack.own_strike {
                self.post_piercing_attack(level, Member::Entity(attacker));
            }
            return;
        };
        if let Some(entity) = self.entities[level].get_mut(attacker).filter(|_| pushes > 0) {
            entity.body.delta[0] *= KNOCKBACK_SLOWDOWN;
            entity.body.delta[2] *= KNOCKBACK_SLOWDOWN;
        }
        if attack.lift {
            self.lift_victim(level, attack.target);
        }
        let living = connection.is_some() || self.entities[level].get(attack.target).is_some_and(|entity| matches!(entity.behavior, Behavior::Mob(_)));
        if blow.smash && living {
            let smasher = Smasher { member: Member::Entity(attacker), position: attack.position, fall_distance: attack.fall_distance };
            self.mace_smash(level, &smasher, victim);
        }
        self.post_attack_effects(level, victim, &source);
        if !attack.own_strike {
            self.remember_victim(level, Member::Entity(attacker), victim);
        }
        if attack.throw {
            self.throw_victim(level, attacker, attack.target);
        }
        let Some(block) = self.entities[level].get(attacker).map(|entity| entity.body.block_position()) else {
            return;
        };
        let difficulty = self.shared.world.effective_difficulty(level, block);
        let world_difficulty = self.shared.difficulty();
        let Some(hit) = self.entities[level].get_mut(attacker).map(|entity| mob::on_hit(entity, (difficulty, world_difficulty), attack)) else {
            return;
        };
        if let Some((sound, source)) = &hit.sound {
            self.play_footstep(level, sound, *source, None);
        }
        if !attack.own_strike {
            self.post_piercing_attack(level, Member::Entity(attacker));
        }
        self.apply_hit(level, (attacker, attack.target), connection, &hit);
    }

    fn mob_blow(&self, level: usize, (attacker, culprit): (i32, &Culprit), attack: &MobAttack) -> MobBlow {
        let unarmed = MobBlow { kind: MOB_ATTACK.get(), knockback: None, smash: false };
        let Some(entity) = self.entities[level].get(attacker).filter(|_| !attack.own_strike) else {
            return unarmed;
        };
        let weapon = culprit.weapon.as_ref();
        let smashing = weapon.is_some_and(|weapon| is_mace(weapon) && can_smash(attack.fall_distance, mob::fall_flying(entity)));
        let kind = weapon.map_or(MOB_ATTACK.get(), |weapon| attack_damage_type(weapon, smashing, MOB_ATTACK.get()));
        let base = mob::state(entity).map_or(0.0, |mob| mob.living.attributes.value(ATTACK_KNOCKBACK)) as f32;
        MobBlow { kind, knockback: Some(base), smash: smashing }
    }

    fn mob_blow_damage(&mut self, level: usize, victim: Member, (source, weapon): (&DamageSource, Option<&ItemStack>), (blow, attack): (&MobBlow, &MobAttack)) -> f32 {
        let Some(weapon) = weapon.filter(|_| blow.knockback.is_some()) else {
            return attack.damage;
        };
        let reads = weapon_reads_loot(weapon, &[DAMAGE, DENSITY]);
        let struck = self.with_struck(level, victim, (source, reads), |struck, random| {
            let damage = struck.weapon_value(random, (weapon, DAMAGE), attack.damage);
            damage + if blow.smash { smash_bonus(weapon, attack.fall_distance, (struck, random)) } else { 0.0 }
        });
        struck.unwrap_or(attack.damage)
    }

    pub(in crate::game) fn remember_victim(&mut self, level: usize, attacker: Member, victim: Member) {
        let hurt = match victim {
            Member::Player(connection) => self.player(connection).map(PlayListener::entity_id),
            Member::Entity(id) => self.entities[level].get(id).filter(|entity| matches!(entity.behavior, Behavior::Mob(_))).map(|_| id),
        };
        match attacker {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.remember_hurt_mob(hurt);
                }
            }
            Member::Entity(id) => {
                let Some(entity) = self.entities[level].get_mut(id) else {
                    return;
                };
                let stamp = entity.tick_count;
                if let Some(mob) = mob::state_mut(entity) {
                    mob.combat.hurt_mob = hurt.map(|hurt| (hurt, stamp));
                }
            }
        }
    }

    pub(in crate::game) fn remember_shot(&mut self, level: usize, owner: Option<u128>, victim: Member) {
        if let Some(shooter) = owner.and_then(|owner| self.member_with_uuid(level, owner)) {
            self.remember_victim(level, shooter, victim);
        }
    }

    pub(in crate::game) fn mob_blocked(&mut self, level: usize, attacker: i32, defender: ConnectionId) {
        let Some(target) = self.player(defender).map(|player| player.entity_id()) else {
            return;
        };
        let Some(entity) = self.entities[level].get(attacker) else {
            return;
        };
        if mob::is_ravager(entity) {
            self.ravager_blocked(level, attacker, target);
        }
    }

    fn throw_victim(&mut self, level: usize, attacker: i32, target: i32) {
        let connection = self.entities[level].player_connection(target);
        let (resistance, position) = match connection {
            Some(connection) => match self.player(connection) {
                Some(player) => (player.attributes().value(KNOCKBACK_RESISTANCE), player.position()),
                None => return,
            },
            None => match self.entities[level].get(target) {
                Some(entity) => (mob::state(entity).map_or(0.0, |mob| mob.living.attributes.value(KNOCKBACK_RESISTANCE)), entity.body.position),
                None => return,
            },
        };
        let Some((power, origin)) = self.entities[level].get(attacker).and_then(|entity| Some((mob::state(entity)?.living.attributes.value(ATTACK_KNOCKBACK), entity.body.position))) else {
            return;
        };
        let random = &mut self.shared.world.levels[level].random;
        let Some(push) = mob::throw_push(random, power - resistance, origin, position) else {
            return;
        };
        self.push_member(level, target, push);
        self.sync_member_velocity(level, target);
    }

    pub(super) fn knockback_resistance_of(&self, level: usize, target: i32) -> f64 {
        match self.entities[level].player_connection(target) {
            Some(connection) => self.player(connection).map_or(0.0, |player| player.attributes().value(KNOCKBACK_RESISTANCE)),
            None => self.entities[level].get(target).and_then(mob::state).map_or(0.0, |mob| mob.living.attributes.value(KNOCKBACK_RESISTANCE)),
        }
    }

    fn lift_victim(&mut self, level: usize, target: i32) {
        let resistance = self.knockback_resistance_of(level, target);
        let lift = f64::from(LIFT) * (1.0 - resistance).max(0.0);
        match self.entities[level].player_connection(target) {
            Some(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.push([0.0, lift, 0.0]);
                }
            }
            None => {
                if let Some(entity) = self.entities[level].get_mut(target) {
                    entity.body.delta[1] += lift;
                }
            }
        }
    }

    pub(super) fn devour(&mut self, level: usize, eater: i32, attack: &MobAttack) {
        let alive = |game: &Game| game.entities[level].get(attack.target).is_some_and(|entity| !entity.removed && !mob::dead_or_dying(entity));
        if !alive(self) {
            return;
        }
        self.mob_attack(level, eater, attack);
        if !alive(self) {
            self.discard_entity(level, attack.target);
        }
    }

    pub(super) fn rider_falls(&mut self, level: usize, fall: &mob::RiderFall) {
        match self.entities[level].player_connection(fall.rider) {
            Some(connection) => self.player_suffers(connection, |player, arena| player.cause_fall_damage(&fall.impact, arena)),
            None => self.affect_mob(level, fall.rider, |entity, place, effects| mob::cause_fall_damage(entity, &fall.impact, place, effects)),
        };
    }

    pub(in crate::game) fn hurt_by_player_attack(&mut self, level: usize, id: i32, player: u128, amount: f32) {
        let Some(culprit) = self.culprit_of(level, player) else {
            return;
        };
        let source = DamageSource { causing: Some(culprit.clone()), direct: Some(culprit), ..DamageSource::of(PLAYER_ATTACK.get()) };
        self.hurt_mob(level, id, &source, amount);
    }

    pub(in crate::game) fn afflict(&mut self, level: usize, source: i32, target: i32, instance: EffectInstance) {
        match self.entities[level].player_connection(target) {
            Some(connection) => {
                let facts = self.loot_facts(Target::Entity(level, source));
                self.player_suffers(connection, |player, arena| player.add_effect_from(instance, facts.as_ref(), arena));
            }
            None => {
                self.affect_mob(level, target, |entity, _, effects| mob::add_effect(entity, instance, effects));
            }
        }
    }

    pub(in crate::game) fn breathe_nautilus(&mut self, level: usize, rider: i32, refresh: bool) {
        let Some(connection) = self.entities[level].player_connection(rider) else {
            return;
        };
        self.player_suffers(connection, |player, arena| {
            if refresh || !player.has_effect(mob::nautilus::BREATH) {
                player.add_effect_from(mob::nautilus::breath(), None, arena);
            }
        });
    }

    pub(in crate::game) fn support_player(&mut self, level: usize, axolotl: i32, player: i32) {
        let Some(connection) = self.entities[level].player_connection(player) else {
            return;
        };
        let facts = self.loot_facts(Target::Entity(level, axolotl));
        self.player_suffers(connection, |player, arena| player.receive_axolotl_support(facts.as_ref(), arena));
    }

    pub(in crate::game) fn player_suffers<T>(&mut self, connection: ConnectionId, act: impl FnOnce(&mut PlayListener, &mut Arena) -> T) -> Option<T> {
        let mut others = Vec::new();
        let result = self.with_arena(connection, &mut others, act);
        self.broadcast_from(connection, &others);
        self.flush_signals(connection);
        result
    }

    fn apply_hit(&mut self, level: usize, (attacker, target): (i32, i32), connection: Option<ConnectionId>, hit: &mob::Hit) {
        let inflicted = hit.inflicted.map(|(effect, ticks)| EffectInstance::new(effect, ticks, 0, false, true));
        match connection {
            Some(connection) => {
                let facts = inflicted.as_ref().and_then(|_| self.loot_facts(Target::Entity(level, attacker)));
                self.player_suffers(connection, |player, arena| {
                    if let Some(ticks) = hit.ignite_ticks {
                        player.ignite_for_ticks(ticks);
                    }
                    if let Some(inflicted) = inflicted {
                        player.add_effect_from(inflicted, facts.as_ref(), arena);
                    }
                });
            }
            None => {
                if let Some(ticks) = hit.ignite_ticks
                    && let Some(entity) = self.entities[level].get_mut(target)
                {
                    mob::ignite(entity, ticks);
                }
                if let Some(inflicted) = inflicted {
                    self.affect_mob(level, target, |entity, _, effects| mob::add_effect(entity, inflicted, effects));
                }
            }
        }
    }

    pub(super) fn send_block_progress(&self, level: usize, block: [i32; 3], packet: &[u8]) {
        for (id, player) in self.in_game() {
            if player.level_index() != level {
                continue;
            }
            let distance: f64 = block.iter().zip(player.position()).map(|(&from, to)| (f64::from(from) - to) * (f64::from(from) - to)).sum();
            if distance < PROGRESS_RANGE_SQUARED {
                crate::game::send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }

    pub(super) fn break_door(&mut self, level: usize, door: [i32; 3], silent: bool) {
        let world = &mut self.shared.world.levels[level];
        world.remove_block(door);
        if !silent {
            world.level_event(DOOR_BROKEN_EVENT, door, 0);
        }
        let left = world.block(door);
        world.level_event(destroyed_by(silent), door, i32::from(left.id()));
        self.send_level_events(level);
    }

    pub(super) fn alert(&mut self, level: usize, alert: &Alert) {
        let target = self.entities[level].player_connection(alert.target).map_or(Member::Entity(alert.target), Member::Player);
        for id in &alert.mobs {
            if alert.alert_others && (self.valid_mob_target(level, *id).is_some() || self.allied(level, Member::Entity(*id), target)) {
                continue;
            }
            if let Some(entity) = self.entities[level].get_mut(*id)
                && matches!(entity.behavior, Behavior::Mob(_))
            {
                super::mob::aim(entity, alert.target);
            }
        }
    }

    pub(super) fn rally(&mut self, level: usize, alert: &Alert) {
        for id in &alert.mobs {
            if let Some(entity) = self.entities[level].get_mut(*id)
                && let Behavior::Mob(mob) = &mut entity.behavior
            {
                mob.target = Some(alert.target);
                mob::set_aggressive(&mut entity.data, true);
            }
        }
    }

    pub(super) fn wake_infested(&mut self, level: usize, id: i32, block: [i32; 3], griefing: bool) {
        let state = self.shared.world.levels[level].block(block);
        let next = if griefing { calcite_data::BlockState::AIR } else {
            let Some(host) = host_block(state.block()) else { return };
            host.default_state().with_properties_of(state)
        };
        if self.cancel_entity_change(level, id, block, next) { return; }
        let uuid = self.entities[level].get(id).map(|entity| entity.uuid);
        let breaker = uuid.and_then(|uuid| self.source_of(level, uuid));
        let facts = self.loot_facts(crate::game::commands::Target::Entity(level, id)).map(|this| EntityParams { this, ..EntityParams::default() });
        let world = &mut self.shared.world.levels[level];
        match (griefing, breaker) {
            (true, Some(breaker)) => {
                world.destroy_block_by(block, breaker, facts.as_ref());
            }
            (true, None) => {
                world.destroy_block(block, true, UPDATE_LIMIT);
            }
            (false, _) => {
                world.set_block(block, next, UPDATE_ALL);
            }
        }
        self.send_level_events(level);
    }

    pub(super) fn merge_into_stone(&mut self, level: usize, id: i32, block: [i32; 3]) -> bool {
        let state = self.shared.world.levels[level].block(block);
        let Some(infested) = infested_block(state.block()) else { return false };
        let next = infested.default_state().with_properties_of(state);
        if self.cancel_entity_change(level, id, block, next) { return false; }
        self.shared.world.levels[level].set_block(block, next, UPDATE_ALL);
        self.send_level_events(level);
        true
    }

    pub(super) fn remove_block_by_mob(&mut self, level: usize, [x, y, z]: [i32; 3], poofs: &[[f64; 3]], silent: bool) {
        let world = &mut self.shared.world.levels[level];
        world.remove_block([x, y, z]);
        let pitch = (!silent).then(|| EGG_BREAK_PITCH + world.random.next_float() * EGG_BREAK_SPREAD);
        self.send_level_events(level);
        let at = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        for poof in poofs {
            let spread = poof.map(|axis| axis as f32);
            self.send_nearby_particles(level, at, &SimpleParticles { particle: particle_id(POOF), position: at, spread, speed: [POOF_SPEED; 3], count: 1 });
        }
        if let Some(pitch) = pitch {
            let position = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
            let sound = Footstep { sound: sound_id(EGG_BREAK_SOUND).into(), volume: EGG_BREAK_VOLUME, pitch, position };
            self.play_footstep(level, &sound, BLOCKS, None);
        }
    }
}
