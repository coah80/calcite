use calcite_items::{EquipmentSlot, ItemStack};

use super::{Game, Listener, Peer};
use super::commands::Target;
use super::entities::{Member, Rival};
use super::attacking::{ATTACK_BUFFER, ATTACK_TOLERANCE};
use super::play::{Hurt, PlayListener};
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::interaction::within_border;

pub struct Standing {
    pub position: [f64; 3],
    pub on_ground: bool,
    pub on_pos: [i32; 3],
    pub area: Aabb,
}

impl Game {
    pub(super) fn standing(&self, level: usize, member: Member) -> Option<Standing> {
        match member {
            Member::Player(connection) => {
                let player = self.player(connection)?;
                let body = player.body();
                Some(Standing { position: body.position, on_ground: body.on_ground, on_pos: body.on_pos(), area: player.bounding_box(&self.shared) })
            }
            Member::Entity(id) => {
                let entity = self.entities[level].get(id)?;
                Some(Standing { position: entity.body.position, on_ground: entity.body.on_ground, on_pos: entity.body.on_pos(), area: entity.bounding_box() })
            }
        }
    }

    pub(super) fn attack_player(&mut self, origin: ConnectionId, victim: ConnectionId, (weapon, eye): (&ItemStack, [f64; 3])) {
        let Some(target) = self.player(victim) else {
            return;
        };
        let (target_id, level, area) = (target.entity_id(), target.level_index(), target.bounding_box(&self.shared));
        let block = target.position().map(|axis| axis.floor() as i32);
        if !within_border(&self.shared.world.levels[level].border, block) {
            return;
        }
        let Some(player) = self.player(origin) else {
            return;
        };
        if !player.within_attack_range(weapon, &area, eye, ATTACK_BUFFER) || PlayListener::pierces(weapon) {
            return;
        }
        if victim == origin {
            self.kick_invalid_attacker(origin);
            return;
        }
        if player.cannot_attack_with(weapon, ATTACK_TOLERANCE) {
            return;
        }
        let base_damage = player.attack_damage();
        if self.shared.combat_hooks.attack {
            let (id,uuid)=(player.uuid(),target.uuid());
            if self.with_plugins(|vm,server|vm.pre_attack(server,id,uuid,true))
                ||self.player(origin).is_none_or(|p|p.level_index()!=level)
                ||self.player(victim).is_none_or(|p|p.level_index()!=level){return;}
        }
        self.player_attack(origin, target_id, (weapon, EquipmentSlot::MainHand, base_damage));
    }

    pub(super) fn can_critical_attack(&mut self, origin: ConnectionId, full_strength: bool) -> bool {
        let Game { peers, shared, .. } = self;
        match peers.get_mut(&origin) {
            Some(Peer { listener: Listener::Play(player), commands, .. }) => full_strength && player.can_critical_attack(shared, commands),
            _ => false,
        }
    }

    pub(super) fn hurt_by_player(&mut self, player: u128, hurt: &Hurt, victim: Target) {
        let Some(connection) = self.player_by_uuid(player) else {
            return;
        };
        let victim = self.loot_facts(victim);
        let hurt = Hurt { blow: self.full_blow(&hurt.blow), ..hurt.clone() };
        self.player_suffers(connection, |player, arena| player.trigger_player_hurt_entity(&hurt, victim.as_ref(), arena));
    }

    pub(super) fn struck(&mut self, victim: ConnectionId, hurt: &Hurt, blocked_stat: Option<i32>) {
        let hurt = Hurt { blow: self.full_blow(&hurt.blow), ..hurt.clone() };
        self.player_suffers(victim, |player, arena| player.struck(&hurt, blocked_stat, arena));
    }

    pub(super) fn bucketed_mob(&mut self, player: u128, main_hand: bool, bucket: calcite_items::ItemStack) {
        let Some(connection) = self.player_by_uuid(player) else {
            return;
        };
        let mut followups = Vec::new();
        self.player_suffers(connection, |player, arena| player.bucketed_mob(main_hand, bucket, &mut followups, arena));
        for followup in followups {
            self.follow_up(connection, followup);
        }
    }

    pub(super) fn wear_held_by(&mut self, level: usize, player: u128, slot: calcite_items::EquipmentSlot) {
        if let Some(connection) = self.player_by_uuid(player) {
            self.wear_wielded(level, super::enchanted_effects::Wielded { owner: Member::Player(connection), slot }, 1);
        }
    }

    pub(super) fn overlay_to(&mut self, player: u128, key: &str) {
        if let Some(connection) = self.player_by_uuid(player) {
            let message = super::text::compound(vec![("translate", calcite_nbt::Tag::String(key.to_owned()))]);
            self.send_system_chat(connection, &super::SystemChat::new(&message, true));
        }
    }

    pub(super) fn spin_rivals(&self, id: ConnectionId) -> Vec<Rival> {
        let Some(spinner) = self.player(id).filter(|player| player.spinning()) else {
            return Vec::new();
        };
        let level = spinner.level_index();
        self.in_game()
            .filter(|(connection, player)| *connection != id && player.level_index() == level && !player.is_spectator())
            .map(|(connection, player)| Rival { connection, entity_id: player.entity_id(), area: player.bounding_box(&self.shared) })
            .collect()
    }

    pub(super) fn jabbable(&self, origin: ConnectionId, target: ConnectionId) -> bool {
        let (Some(jabber), Some(victim)) = (self.player(origin), self.player(target)) else {
            return false;
        };
        if victim.is_invulnerable() || !victim.is_alive() || victim.is_spectator() || !self.shared.world.player_can_harm_player(jabber.profile.id, victim.profile.id) {
            return false;
        }
        let entities = &self.entities[jabber.level_index()];
        let root = |vehicle: Option<i32>| vehicle.map(|vehicle| entities.root_vehicle(vehicle));
        root(jabber.vehicle()).is_none() || root(jabber.vehicle()) != root(victim.vehicle())
    }
}
