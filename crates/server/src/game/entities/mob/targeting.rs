use std::sync::LazyLock;

use calcite_ai::brain::EntityRef;
use calcite_ai::brain::keys::ATTACK_TARGET;

use super::state;
use crate::game::entities::entity::Entity;

const BRAIN_TARGETERS: [&str; 9] = [
    "minecraft:piglin",
    "minecraft:piglin_brute",
    "minecraft:hoglin",
    "minecraft:zoglin",
    "minecraft:axolotl",
    "minecraft:frog",
    "minecraft:warden",
    "minecraft:breeze",
    "minecraft:creaking",
];

static BRAIN_TARGETER_KINDS: LazyLock<Vec<usize>> = LazyLock::new(|| {
    let types = calcite_data::entity_types();
    BRAIN_TARGETERS.iter().map(|name| types.iter().position(|kind| kind.name == *name).expect("a vanilla entity type")).collect()
});

pub fn targets_from_brain(kind: usize) -> bool {
    BRAIN_TARGETER_KINDS.contains(&kind)
}

impl crate::game::Game {
    pub(in crate::game::entities) fn review_target(&mut self, level: usize, id: i32, old: Option<i32>, effects: &mut Vec<crate::game::entities::tick::Effect>) {
        use crate::game::entities::{Member, tick::Effect};
        use calcite_plugins::Change;
        let Some(entity) = self.entities[level].get(id) else { return };
        let selected = get_target(entity);
        if old == selected { return; }
        let uuid = entity.uuid;
        let member = selected.and_then(|id| self.entities[level].member(id));
        let target = member.and_then(|m| self.member_uuid(level, m));
        let reason = match member {
            Some(_) if state(entity).and_then(|mob| mob.combat.hurt_by_mob).is_some_and(|attacker| Some(attacker.uuid) == target) => "TARGET_ATTACKED_ENTITY",
            Some(Member::Player(_)) => "CLOSEST_PLAYER",
            Some(Member::Entity(_)) => "CLOSEST_ENTITY",
            None if old.is_some_and(|id| self.entities[level].member(id).is_none()) => "TARGET_DIED",
            None => "FORGOT_TARGET",
        };
        let next = match self.with_plugins(|vm, game| vm.target_event(game, uuid, target, reason)) {
            Change::Keep => return,
            Change::Cancel => old,
            Change::Replace(value) if value == target => return,
            Change::Replace(value) => value.and_then(|uuid| self.member_with_uuid(level, uuid)).and_then(|m| match m {
                Member::Entity(id) => Some(id),
                Member::Player(player) => self.player(player).filter(|p| p.level_index() == level).map(|p| p.entity_id()),
            }),
        };
        if let Some(entity) = self.entities[level].get_mut(id) {
            let brain = targets_from_brain(entity.kind);
            if let Some(mob) = super::state_mut(entity) {
                mob.target = next;
                if brain && let Some(thinker) = mob.thinker.as_deref_mut() {
                    if let Some(target) = next { thinker.mind.memories.set(ATTACK_TARGET, EntityRef(target)); }
                    else { thinker.mind.memories.erase(calcite_ai::brain::MemoryKind::AttackTarget); }
                }
            }
        }
        effects.retain(|effect| match effect {
            Effect::Attack(attack) | Effect::Devour(attack) => Some(attack.target) != selected,
            Effect::Shoot(shot) => Some(shot.target) != selected,
            Effect::ThrowTrident(id, _) | Effect::ThrowIceBall(id, _) | Effect::WitchThrow(id) => Some(*id) != selected,
            Effect::ShootCrossbow | Effect::Lob(_) | Effect::Fireball(_) => false,
            _ => true,
        });
    }
}

pub fn get_target(entity: &Entity) -> Option<i32> {
    let mob = state(entity)?;
    if !targets_from_brain(entity.kind) {
        return mob.target;
    }
    mob.thinker.as_deref().and_then(|thinker| thinker.mind.memories.get_copy(ATTACK_TARGET)).map(|EntityRef(id)| id)
}
