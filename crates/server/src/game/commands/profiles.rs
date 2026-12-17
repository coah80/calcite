use super::super::{Game, translatable};
use super::arguments::Profiles;
use super::message::{CommandError, failure};
use super::source::CommandSource;
use crate::messages::{ConnectionId, Profile, valid_player_name};
use crate::services::Services;

impl Game {
    pub(in crate::game) fn resolve_profiles(
        &mut self,
        profiles: &Profiles,
        source: &CommandSource,
    ) -> Result<Vec<Profile>, CommandError> {
        match profiles {
            Profiles::Selector(selector) => {
                let players = self.find_players(selector, source)?;
                if players.is_empty() {
                    return Err(failure("argument.entity.notfound.player", Vec::new()));
                }
                Ok(players
                    .into_iter()
                    .filter_map(|id| self.player(id))
                    .map(|player| Profile {
                        id: player.profile.id,
                        name: player.profile.name.clone(),
                        properties: Vec::new(),
                    })
                    .collect())
            }
            Profiles::Name(name) => self.shared.profile_named(name).map(|profile| vec![profile]).ok_or_else(|| failure("argument.player.unknown", Vec::new())),
        }
    }

    pub(in crate::game) fn lookup_name(&mut self, name: &str) -> Option<Profile> {
        self.shared.profile_named(name)
    }

    pub(in crate::game) fn send_player_permission_level(&mut self, id: ConnectionId) {
        self.refresh_plugin_commands(id, false);
        let (Some(player), Some(peer)) = (self.player(id), self.peers.get(&id)) else {
            return;
        };
        player.send_permission_level(&peer.commands, self.shared.players.op_level(player.profile.id));
    }

    pub(in crate::game) fn kick_unlisted_players(&mut self) {
        let properties = &self.shared.properties;
        if !properties.enforce_whitelist || !properties.white_list {
            return;
        }
        let unlisted: Vec<ConnectionId> = self
            .in_game()
            .filter(|(_, player)| !self.shared.players.is_whitelisted(player.profile.id))
            .map(|(id, _)| id)
            .collect();
        for id in unlisted {
            self.disconnect(id, translatable("multiplayer.disconnect.not_whitelisted"));
        }
    }
}

pub(in crate::game) fn lookup_game_profile(services: &Services, name: &str, resolve_offline: bool) -> Option<Profile> {
    let unknown = || resolve_offline.then(|| Profile::offline(name.to_owned()));
    if !valid_player_name(name) {
        return unknown();
    }
    services.find_profile_by_name(name).or_else(unknown)
}
