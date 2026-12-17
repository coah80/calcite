use calcite_items::ItemStack;
use calcite_java::uuid::uuid_to_string;
use calcite_java::mth;
use calcite_protocol::play::SimpleParticles;

use super::Game;
use super::enchanted::{DAMAGE, weapon_reads_loot};
use super::entities::Member;
use super::entities::mob;
use super::play::DamageSource;
use super::sounds::{PLAYERS, SoundEvent};
use crate::physics::Aabb;

const SWEEP_SOUND: &str = "minecraft:entity.player.attack.sweep";
const SWEEP_PARTICLE: &str = "minecraft:sweep_attack";
const REACH: [f64; 3] = [1.0, 0.25, 1.0];
const MAX_DISTANCE_SQUARED: f64 = 9.0;
const SWEEP_KNOCKBACK: f64 = 0.4;

pub struct Sweep {
    pub attacker: Member,
    pub level: usize,
    pub position: [f64; 3],
    pub mid_height: f64,
    pub yaw: f32,
    pub damage: f32,
    pub strength: f32,
}

fn distance_squared(from: [f64; 3], to: [f64; 3]) -> f64 {
    (0..3).map(|axis| (to[axis] - from[axis]) * (to[axis] - from[axis])).sum()
}

impl Game {
    pub(in crate::game) fn member_team(&self, level: usize, member: Member) -> Option<String> {
        let holder = match member {
            Member::Player(connection) => self.player(connection)?.profile.name.clone(),
            Member::Entity(id) => uuid_to_string(self.entities[level].get(id)?.uuid),
        };
        self.scoreboard.team_of(&holder).map(|team| team.name.clone())
    }

    fn sweepable(&self, level: usize, member: Member, area: &Aabb) -> Option<[f64; 3]> {
        match member {
            Member::Player(connection) => {
                let player = self.player(connection).filter(|player| !player.is_spectator())?;
                player.bounding_box(&self.shared).intersects(area).then(|| player.position())
            }
            Member::Entity(id) => {
                let entity = self.entities[level].get(id)?;
                let stand_marker = mob::armor_stand(entity).is_some_and(|stand| stand.marker());
                (mob::state(entity).is_some() && !stand_marker && entity.bounding_box().intersects(area)).then_some(entity.body.position)
            }
        }
    }

    fn swept(&self, level: usize, (attacker, target): (Member, Member), area: &Aabb, center: [f64; 3]) -> Vec<Member> {
        self.entities[level]
            .members_near(area)
            .into_iter()
            .filter(|&member| member != attacker && member != target)
            .filter(|&member| !self.allied(level, attacker, member))
            .filter(|&member| self.sweepable(level, member, area).is_some_and(|position| distance_squared(center, position) < MAX_DISTANCE_SQUARED))
            .collect()
    }

    pub(super) fn sweep_attack(&mut self, (target, area): (Member, Aabb), weapon: &ItemStack, (sweep, source): (&Sweep, &DamageSource)) {
        let level = sweep.level;
        self.play_sound(level, &SoundEvent { name: SWEEP_SOUND, source: PLAYERS }, sweep.position, 1.0, 1.0);
        let radians = sweep.yaw * mth::DEG_TO_RAD;
        let (sin, cos) = (mth::sin(f64::from(radians)), mth::cos(f64::from(radians)));
        for member in self.swept(level, (sweep.attacker, target), &area.inflate(REACH), sweep.position) {
            let reads = weapon_reads_loot(weapon, &[DAMAGE]);
            let Some(damage) = self.with_struck(level, member, (source, reads), |struck, random| struck.weapon_value(random, (weapon, DAMAGE), sweep.damage)) else {
                continue;
            };
            let damage = damage * sweep.strength;
            let hurt = match member {
                Member::Player(connection) => self.apply_player_hit(connection,source,Some(damage),calcite_plugins::HitStyle::Sweep,None,|player,arena,input|{
                let hurt = player.receive_hit(source,input,arena);
                    if hurt {
                        player.shove(SWEEP_KNOCKBACK as f32, (f64::from(sin), f64::from(-cos)));
                    }
                    hurt
                }),
                Member::Entity(id) => self.entity_hit(level,id,source,damage,calcite_plugins::HitStyle::Sweep).and_then(|damage|self.affect_mob(level, id, |entity, place, effects| {
                    let hurt = mob::hurt(entity, source, damage, place, effects);
                    if hurt && mob::state(entity).is_some() {
                        mob::knock_back(entity, source, (SWEEP_KNOCKBACK, f64::from(sin), f64::from(-cos)), (damage, false), effects);
                    }
                    hurt
                })),
            };
            if hurt == Some(true) {
                self.post_attack_effects(level, member, source);
            }
        }
        let (dx, dz) = (f64::from(-sin), f64::from(cos));
        let particle = calcite_data::particle_id(SWEEP_PARTICLE);
        let [x, _, z] = sweep.position;
        let particles = SimpleParticles { particle, position: [x + dx, sweep.mid_height, z + dz], spread: [dx as f32, 0.0, dz as f32], speed: [0.0; 3], count: 0 };
        self.send_nearby_particles(level, particles.position, &particles);
    }
}
