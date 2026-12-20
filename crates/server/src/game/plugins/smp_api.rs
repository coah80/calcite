use super::super::{Game, send};
use crate::world::block_entities::sign::TextSlot;
use calcite_plugins::{Location, Smp};
use calcite_protocol::play;

impl Smp for Game {
    fn player_transfer(&self, player: u128, host: &str, port: i32) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        let Ok(packet) = play::transfer(host, port) else {
            return false;
        };
        send(&self.peers[&id].commands, packet);
        true
    }

    fn player_cookie(&self, player: u128, key: &str, data: Option<&[u8]>) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        let Ok(packet) = play::cookie_packet(key, data) else {
            return false;
        };
        send(&self.peers[&id].commands, packet);
        true
    }

    fn spectator_target(&self, player: u128) -> Option<u128> {
        let player = self.player(self.player_by_uuid(player)?)?;
        Some(self.view(player.camera()?)?.uuid())
    }

    fn set_spectator_target(&mut self, player: u128, target: Option<u128>) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        if !self.player(id).is_some_and(|p| p.is_spectator()) {
            return false;
        }
        let target = match target {
            Some(uuid) => match self.target_by_uuid(uuid) {
                Some(target) => Some(target),
                None => return false,
            },
            None => None,
        };
        self.set_camera(id, target);
        true
    }

    fn open_sign(&mut self, player: u128, world: usize, pos: [i32; 3], front: bool) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        self.with_player(id, |player, commands, shared| {
            if player.level_index() != world || shared.world.levels[world].sign(pos).is_none() {
                return false;
            }
            let slot = if front { TextSlot::Front } else { TextSlot::Back };
            player.open_sign_editor(pos, slot, commands, shared);
            true
        })
        .unwrap_or(false)
    }

    fn send_sign(&self, player: u128, location: Location, data: &calcite_nbt::Compound) {
        let Some(id) = self.player_by_uuid(player) else {
            return;
        };
        if self.player(id).is_none_or(|p| p.level_index() != location.world) {
            return;
        }
        let pos = location.position.map(|v| v.floor() as i32);
        let level = &self.shared.world.levels[location.world];
        if !level.is_in_world_bounds(pos) {
            return;
        }
        let kind = if level.block(pos).block().name().ends_with("_hanging_sign") {
            "minecraft:hanging_sign"
        } else {
            "minecraft:sign"
        };
        let kind = calcite_data::entry_id("minecraft:block_entity_type", kind).expect("sign type");
        send(
            &self.peers[&id].commands,
            play::block_entity_data(play::pack_position(pos), kind as i32, data),
        );
    }
}
