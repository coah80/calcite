use calcite_data::damage_type_ids::MOB_ATTACK;
use calcite_items::ItemStack;

use super::members::Member;
use super::mob::{self, Ram};
use crate::game::Game;
use crate::game::block_drops::item_entity;
use crate::game::play::DamageSource;

const BLOCKED_FACTOR: f64 = 0.5;

impl Game {
    pub(super) fn ram(&mut self, level: usize, attacker: i32, ram: &Ram) {
        let Some(mut culprit) = self.mob_culprit(level, attacker) else {
            return;
        };
        culprit.position = ram.position;
        let source = DamageSource {
            kind: ram.kind,
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let connection = self.entities[level].player_connection(ram.target);
        let hurt = match connection {
            Some(connection) => self.hurt_player(connection, &source, ram.damage),
            None => self.hurt_mob(level, ram.target, &source, ram.damage),
        };
        if hurt == Some(true) {
            let victim = connection.map_or(Member::Entity(ram.target), Member::Player);
            self.post_attack_effects(level, victim, &source);
        }
        let blocked = ram.shield_check && connection.is_some_and(|connection| {
            let source = DamageSource { kind: MOB_ATTACK.get(), ..source.clone() };
            self.player_suffers(connection, |player, arena| player.blocks_with_item(&source, ram.damage, arena)) == Some(true)
        });
        let power = if blocked { BLOCKED_FACTOR * ram.power } else { ram.power };
        let [x, _, z] = ram.direction;
        match connection {
            Some(connection) => {
                self.player_suffers(connection, |player, _| player.shove_by(power, (x, z)));
            }
            None => {
                self.affect_mob(level, ram.target, |entity, _, effects| {
                    mob::knock_back(entity, &source, (power, x, z), (ram.damage, false), effects);
                });
            }
        }
    }

    pub(super) fn toss(&mut self, level: usize, stack: ItemStack, position: [f64; 3], delta: [f64; 3]) {
        if let Some(entity) = item_entity(&self.shared, position, Some(delta), stack, 0) {
            self.spawn_entity(level, entity);
        }
    }
}
