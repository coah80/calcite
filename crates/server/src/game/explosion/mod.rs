mod hurt;

use crate::world::game_events::{Context, Source as GameSource};
use calcite_data::{GameEvent, SoundHolder};
use calcite_data::damage_type_ids::{EXPLOSION, PLAYER_EXPLOSION};
use calcite_data::game_rule_ids::{BLOCK_DROPS, BLOCK_EXPLOSION_DROP_DECAY, MOB_EXPLOSION_DROP_DECAY, MOB_GRIEFING, TNT_EXPLODES, TNT_EXPLOSION_DROP_DECAY};
use calcite_java::uuid::uuid_to_string;
use calcite_nbt::Tag;
use calcite_protocol::play::{self, Explode, ExplosionParticle, ExplosionSound};

use super::entities::projectile::Throwable;
use super::entities::{Behavior, Entity, OrbAwards, mob};
use super::play::{Culprit, DamageSource};
use super::sounds::sound_id;
use super::{Game, send};
use crate::world::Level;
use crate::world::explosion::{Blast, BlastDrops, BlastPositions, BlastRules, BlastSpawns, BlockInteraction, Calculator, Cause};
use crate::world::tnt::Primed;
use calcite_random::LegacyRandom;

const EXPLODE_EVENT: &str = "minecraft:explode";
const SMALL_PARTICLE: &str = "minecraft:explosion";
const LARGE_PARTICLE: &str = "minecraft:explosion_emitter";
const BLOCK_PARTICLES: [(&str, f32, f32, i32); 2] = [("minecraft:poof", 0.5, 1.0, 1), ("minecraft:smoke", 1.0, 1.0, 1)];
const EXPLODE_SOUND: &str = "minecraft:entity.generic.explode";
const GUST_PARTICLES: [&str; 2] = ["minecraft:gust_emitter_small", "minecraft:gust_emitter_large"];
const PACKET_RANGE: f64 = 4096.0;
const TNT: &str = "minecraft:tnt";
const INDIRECT_SOURCE_CLASSES: [&str; 3] = ["PrimedTnt", "LivingEntity", "Projectile"];

fn has_indirect_source(source: &Source) -> bool {
    INDIRECT_SOURCE_CLASSES.iter().any(|class| calcite_data::entity_is(source.kind, class))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    Tnt,
    Block,
    Mob,
    Trigger,
    Inert,
}

#[derive(Clone)]
pub struct Source {
    pub id: i32,
    pub kind: usize,
    pub uuid: u128,
    pub name: Tag,
    pub position: [f64; 3],
    pub in_water: bool,
    pub projectile_fire: Option<bool>,
}

impl Source {
    pub fn of(entity: &Entity) -> Source {
        Source {
            id: entity.id,
            kind: entity.kind,
            uuid: entity.uuid,
            name: entity.display_name(None),
            position: entity.body.position,
            in_water: entity.in_water(),
            projectile_fire: entity.projectile_fire(),
        }
    }
}

pub struct Explosion {
    pub center: [f64; 3],
    pub radius: f32,
    pub fire: bool,
    pub interaction: Interaction,
    pub calculator: Calculator,
    pub source: Option<Source>,
    pub owner: Option<u128>,
    pub silent: bool,
    pub damage: Option<usize>,
    pub wind: Option<Wind>,
    pub shaped: Option<Shaped>,
}

pub struct Shaped {
    pub damages: bool,
    pub knockback: Option<f32>,
    pub attributed: bool,
    pub particles: [Option<&'static [u8]>; 2],
    pub block_particles: Vec<(&'static [u8], f32, f32, i32)>,
    pub sound: Option<SoundHolder>,
}

struct Shown {
    particles: [Option<Vec<u8>>; 2],
    block_particles: Vec<(Vec<u8>, f32, f32, i32)>,
    sound: Option<SoundHolder>,
}

fn shown(explosion: &Explosion) -> Shown {
    if let Some(shaped) = &explosion.shaped {
        return Shown {
            particles: shaped.particles.map(|particle| particle.map(<[u8]>::to_vec)),
            block_particles: shaped.block_particles.iter().map(|&(particle, scaling, speed, weight)| (particle.to_vec(), scaling, speed, weight)).collect(),
            sound: shaped.sound,
        };
    }
    match explosion.wind {
        Some(wind) => Shown { particles: GUST_PARTICLES.map(|name| Some(particle(name))), block_particles: Vec::new(), sound: Some(SoundHolder::Registered(wind.sound)) },
        None => Shown {
            particles: [Some(particle(SMALL_PARTICLE)), Some(particle(LARGE_PARTICLE))],
            block_particles: BLOCK_PARTICLES.iter().map(|&(name, scaling, speed, weight)| (particle(name), scaling, speed, weight)).collect(),
            sound: Some(SoundHolder::Registered(EXPLODE_SOUND)),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub knockback: f32,
    pub sound: &'static str,
}

fn particle(name: &str) -> Vec<u8> {
    let id = calcite_data::particle_id(name);
    let mut bytes = Vec::new();
    calcite_protocol::write_varint(&mut bytes, id);
    bytes
}

struct Spawns<'a> {
    awards: OrbAwards<'a>,
}

impl BlastSpawns for Spawns<'_> {
    fn award(&mut self, random: &mut LegacyRandom, level: &Level, position: [f64; 3], amount: i32) {
        self.awards.award(random, level, position, amount);
    }

    fn prime(&mut self, _: &mut Level, primed: Primed) {
        self.awards.keep_primed(&primed);
    }
}

impl Game {
    fn block_interaction(&self, interaction: Interaction) -> BlockInteraction {
        let rules = &self.shared.world.rules;
        let decay = |rule| if rules.boolean(rule) { BlockInteraction::DestroyWithDecay } else { BlockInteraction::Destroy };
        match interaction {
            Interaction::Tnt => decay(TNT_EXPLOSION_DROP_DECAY),
            Interaction::Block => decay(BLOCK_EXPLOSION_DROP_DECAY),
            Interaction::Mob if rules.boolean(MOB_GRIEFING) => decay(MOB_EXPLOSION_DROP_DECAY),
            Interaction::Mob => BlockInteraction::Keep,
            Interaction::Trigger => BlockInteraction::TriggerBlock,
            Interaction::Inert => BlockInteraction::Keep,
        }
    }

    fn explosion_cause(&self, level: usize, owner: Option<u128>) -> Option<(Cause, Culprit)> {
        let uuid = owner?;
        let searched = std::iter::once(level).chain((0..self.entities.len()).filter(|&other| other != level));
        for place in searched {
            if let Some((_, player)) = self.in_game().find(|(_, player)| player.level_index() == place && player.uuid() == uuid) {
                return Some((Cause::Player(uuid), player.culprit(&self.scoreboard).aimed(player.aim(&self.shared))));
            }
            if let Some(id) = self.entities[place].entity_with_uuid(uuid) {
                return Some((Cause::Mob(uuid), self.mob_culprit(place, id)?));
            }
        }
        None
    }

    pub(in crate::game) fn source_culprit(&self, source: &Source) -> Culprit {
        Culprit {
            aim: None,
            entity_id: source.id,
            kind: source.kind,
            uuid: source.uuid,
            score_name: uuid_to_string(source.uuid),
            name: source.name.clone(),
            position: source.position,
            creative: false,
            team: self.scoreboard.team_of(&uuid_to_string(source.uuid)).map(|team| team.name.clone()),
            held_name: None,
            mob: false,
            living: false,
            player: false,
            may_build: true,
            weapon: None,
            worn_enchantments: Vec::new(),
            loot_facts: None,
            drop_random: None,
            pierces: false,
            disables_blocking: 0.0,
            throws: None,
            projectile_fire: source.projectile_fire,
            tamer: None,
        }
    }

    fn source_facts(&self, level: usize, id: i32) -> Option<calcite_loot::EntityParams> {
        let member = self.entities[level].member(id)?;
        let this = self.loot_facts(super::commands::Target::of(level, member))?;
        let mut params = calcite_loot::EntityParams { this, ..calcite_loot::EntityParams::default() };
        self.resolve_loot_texts(&mut params);
        Some(params)
    }

    pub(in crate::game) fn explode(&mut self, level: usize, explosion: Explosion) {
        self.explode_with_source_policy(level, explosion, true);
    }

    pub(in crate::game) fn explode_with_source_policy(&mut self, level: usize, explosion: Explosion, exclude_source: bool) {
        self.post_explode_event(level, &explosion);
        let cause = self.explosion_cause(level, explosion.owner);
        let direct = explosion.source.as_ref().map(|source| self.source_culprit(source));
        let kind = if cause.is_some() && direct.is_some() { &PLAYER_EXPLOSION } else { &EXPLOSION };
        let mut damage = DamageSource::of(explosion.damage.unwrap_or(kind.get()));
        damage.position = explosion.damage.map(|_| explosion.center);
        damage.direct = direct;
        damage.causing = cause.as_ref().map(|(_, culprit)| culprit.clone());
        if explosion.shaped.as_ref().is_some_and(|shaped| shaped.attributed) {
            damage.position = None;
            damage.direct = damage.causing.clone();
        }
        let harm = match &explosion.shaped {
            Some(shaped) => (shaped.damages, Some(shaped.knockback.unwrap_or(1.0))),
            None => (explosion.wind.is_none(), explosion.wind.map(|wind| wind.knockback)),
        };
        let charge = explosion.source.as_ref().and_then(|source| Throwable::of(calcite_data::entity_types()[source.kind].name));
        let griefing = self.shared.world.rules.boolean(MOB_GRIEFING);
        let indirect = cause.as_ref().map(|(cause, _)| *cause).filter(|_| explosion.source.as_ref().is_some_and(has_indirect_source));
        let mob_caused = self.mob_caused(level, explosion.source.as_ref(), indirect);
        let blast = Blast {
            center: explosion.center,
            radius: explosion.radius,
            fire: explosion.fire,
            interaction: self.block_interaction(explosion.interaction),
            calculator: explosion.calculator,
            source_kind: explosion.source.as_ref().map(|source| source.kind),
            source_facts: explosion.source.as_ref().and_then(|source| self.source_facts(level, source.id)),
            wind_charge: charge.is_some_and(Throwable::wind_charge),
            thrown_wind_charge: charge == Some(Throwable::WindCharge),
            triggers_blocks: griefing || charge != Some(Throwable::BreezeWindCharge),
            mob_caused,
            player_gathers: self.player_gathers(indirect),
            cause: indirect,
        };
        let mut positions = self.shared.world.levels[level].exploded_positions(&blast);
        self.hurt_by_explosion(level, &blast, explosion.source.as_ref(), exclude_source, (&damage, harm));
        let mut blast = blast;
        if blast.interacts_with_blocks() {
            self.plugin_explosion(level, &mut blast, explosion.source.as_ref(), &mut positions);
            self.explode_blocks(level, &blast, &mut positions, &damage);
            blast.radius = explosion.radius;
        }
        if blast.fire {
            self.shared.world.levels[level].explosion_fire(&positions);
        }
        self.remove_blasted_protectors(level, &damage);
        self.send_explosion(level, &blast, (positions.len() as i32, &shown(&explosion)), explosion.silent);
    }

    fn mob_caused(&self, level: usize, source: Option<&Source>, cause: Option<Cause>) -> bool {
        let Some(source) = source else {
            return false;
        };
        let name = calcite_data::entity_types()[source.kind].name;
        if name == TNT || Throwable::of(name).is_some() {
            return matches!(cause, Some(Cause::Mob(_)));
        }
        self.entities[level].get(source.id).is_some_and(|entity| matches!(entity.behavior, Behavior::Mob(_)) && mob::armor_stand(entity).is_none())
    }

    fn player_gathers(&self, cause: Option<Cause>) -> bool {
        let Some(Cause::Player(uuid)) = cause else {
            return false;
        };
        self.in_game().any(|(_, player)| player.uuid() == uuid && !player.is_creative() && !player.is_spectator())
    }

    fn post_explode_event(&mut self, level: usize, explosion: &Explosion) {
        let source = explosion.source.as_ref().map(|source| {
            self.source_of(level, source.uuid).unwrap_or(GameSource { uuid: source.uuid, ..GameSource::default() })
        });
        let context = self.with_online_player(Context::of(source, None));
        self.shared.world.levels[level].game_event(GameEvent::named(EXPLODE_EVENT), explosion.center, context);
    }

    fn explode_blocks(&mut self, level: usize, blast: &Blast, positions: &mut BlastPositions, damage: &DamageSource) {
        let place = &mut self.shared.world.levels[level];
        place.shuffle_blast(positions);
        if place.blast_is_air(positions) {
            return;
        }
        let rules = BlastRules {
            tnt_explodes: self.shared.world.rules.boolean(TNT_EXPLODES),
            block_drops: self.shared.world.rules.boolean(BLOCK_DROPS),
        };
        let mut drops = BlastDrops::default();
        for pos in positions.iter() {
            let place = &self.shared.world.levels[level];
            let state = place.block(pos);
            if state.is_air() {
                if place.blast_effects_pending() {
                    self.remove_blasted_protectors(level, damage);
                }
                continue;
            }
            if rules.tnt_explodes && place.plugin_events.smp.prime && blast.interaction != BlockInteraction::TriggerBlock
                && crate::world::tnt::is_tnt(state.block()) && self.cancel_prime(level, pos, "EXPLOSION", Some(blast.center.map(|v| v.floor() as i32)), blast.cause.map(Cause::uuid)) { continue; }
            let Game { entities, shared, .. } = self;
            let (world, ids) = shared.world_and_ids();
            let mut spawns = Spawns { awards: OrbAwards { store: &mut entities[level], ids, spawned: Vec::new() } };
            world.levels[level].explosion_hit(pos, state, blast, &rules, &mut drops, &mut spawns);
            let spawned = spawns.awards.spawned;
            self.track_spawned(level, &spawned);
            self.remove_blasted_protectors(level, damage);
        }
        self.shared.world.levels[level].pop_blast_drops(drops);
    }

    fn send_explosion(&self, level: usize, blast: &Blast, (block_count, shown): (i32, &Shown), silent: bool) {
        let [small, large] = &shown.particles;
        let particle = if blast.is_small() { small } else { large };
        let sound = shown.sound.filter(|_| !silent).map(|sound| match sound {
            SoundHolder::Registered(name) => ExplosionSound::Registered(sound_id(name) as i32),
            SoundHolder::Direct(name, range) => ExplosionSound::Direct(name, range),
        });
        let block_particles: Vec<ExplosionParticle> = shown
            .block_particles
            .iter()
            .map(|(particle, scaling, speed, weight)| ExplosionParticle { particle, scaling: *scaling, speed: *speed, weight: *weight })
            .collect();
        for (id, player) in self.in_game() {
            if player.level_index() != level {
                continue;
            }
            let [x, y, z] = [0, 1, 2].map(|axis| player.position()[axis] - blast.center[axis]);
            if x * x + y * y + z * z >= PACKET_RANGE {
                continue;
            }
            let packet = play::explode(&Explode {
                center: blast.center,
                radius: blast.radius,
                block_count,
                particle: particle.as_deref(),
                sound,
                block_particles: &block_particles,
            })
            .expect("an identifier fits an explosion packet");
            send(&self.peers[&id].commands, packet);
        }
    }
}
