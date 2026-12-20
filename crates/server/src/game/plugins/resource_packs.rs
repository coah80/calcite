use std::collections::HashMap;

use calcite_java::uuid::uuid_to_string;
use calcite_plugins::Message;
use calcite_protocol::configuration::ResourcePackPush;
use calcite_protocol::{Component, play};

use super::{Game, component, send};
use crate::game::{Listener, translatable};
use crate::log;
use crate::messages::ConnectionId;

#[derive(Default)]
pub(in crate::game) struct ResourcePacks {
    packs: HashMap<u128, (String, bool)>,
    latest: Option<(u128, i32)>,
}

impl ResourcePacks {
    pub(in crate::game) fn contains(&self, id: u128) -> bool {
        self.packs.contains_key(&id)
    }

    pub(in crate::game) fn track(&mut self, push: &ResourcePackPush) {
        self.packs
            .insert(push.id, (push.hash.to_owned(), push.required));
        if self.latest.is_some_and(|(id, _)| id == push.id) {
            self.latest = None;
        }
    }

    fn remove(&mut self, id: Option<u128>) {
        if let Some(id) = id {
            self.packs.remove(&id);
        } else {
            self.packs.clear();
        }
        if self
            .latest
            .is_some_and(|(latest, _)| id.is_none_or(|id| id == latest))
        {
            self.latest = None;
        }
    }

    pub(in crate::game) fn response(
        &mut self,
        name: &str,
        id: u128,
        action: i32,
    ) -> Option<Component> {
        let (_, required) = self.packs.get(&id)?;
        self.latest = Some((id, action));
        if *required && matches!(action, 1 | 2 | 5 | 6) {
            log::info(&format!(
                "Disconnecting {name} due to resource pack {} rejection",
                uuid_to_string(id)
            ));
            return Some(translatable("multiplayer.requiredTexturePrompt.disconnect"));
        }
        None
    }

    pub(super) fn status(&self) -> Option<(i32, Option<String>)> {
        let (id, action) = self.latest?;
        let (hash, _) = self.packs.get(&id)?;
        Some((action, (!hash.is_empty()).then(|| hash.clone())))
    }
}

impl Game {
    pub(super) fn push_pack(
        &mut self,
        player: u128,
        id: u128,
        url: &str,
        hash: &str,
        required: bool,
        prompt: Option<&Message>,
    ) {
        let Some(peer) = self
            .player_by_uuid(player)
            .and_then(|key| self.peers.get_mut(&key))
        else {
            return;
        };
        let Listener::Play(listener) = &mut peer.listener else {
            return;
        };
        let prompt = prompt.map(component);
        let push = ResourcePackPush {
            id,
            url,
            hash,
            required,
            prompt: prompt.as_ref(),
        };
        if let Ok(packet) = play::resource_pack_push(&push) {
            listener.resource_packs.track(&push);
            send(&peer.commands, packet);
        }
    }

    pub(super) fn pop_pack(&mut self, player: u128, id: Option<u128>) {
        let Some(peer) = self
            .player_by_uuid(player)
            .and_then(|key| self.peers.get_mut(&key))
        else {
            return;
        };
        let Listener::Play(listener) = &mut peer.listener else {
            return;
        };
        listener.resource_packs.remove(id);
        send(&peer.commands, play::resource_pack_pop(id));
    }

    pub(in crate::game) fn pack_response(&mut self, origin: ConnectionId, id: u128, action: i32) {
        self.with_plugins(|plugins, game| {
            let Some(player) = game.player(origin) else {
                return;
            };
            let uuid = player.profile.id;
            plugins.resource_pack_status(game, uuid, id, action);
        });
    }
}
