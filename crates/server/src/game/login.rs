use super::{Game, Listener};
use std::mem;
use std::net::SocketAddr;

use calcite_protocol::Component;
use calcite_protocol::login::{COMPRESSION, login_finished, setup_compression};

use super::{Shared, translatable};
use crate::messages::{Command, Profile, requested_compression};

#[derive(Default)]
enum Stage {
    #[default]
    Hello,
    Verifying(Profile),
    WaitingForDuplicates(Profile),
    Switching(Profile),
}

pub enum Verification {
    Unchanged,
    Refused(Component),
    Failed(&'static str),
    Accepted(u128, bool),
}

#[derive(Default)]
pub struct LoginListener {
    ticks: u32,
    stage: Stage,
    requested_name: Option<String>,
    compression: Option<usize>,
}

impl LoginListener {
    pub fn request(&mut self, name: String) {
        self.requested_name = Some(name);
    }

    pub fn requested_name(&self) -> Option<&str> {
        self.requested_name.as_deref()
    }

    pub fn verify(&mut self, profile: Profile) {
        self.stage = Stage::Verifying(profile);
    }

    pub fn profile(&self) -> Option<&Profile> {
        match &self.stage {
            Stage::Hello => None,
            Stage::Verifying(profile)
            | Stage::WaitingForDuplicates(profile)
            | Stage::Switching(profile) => Some(profile),
        }
    }

    pub fn check(
        &self,
        address: SocketAddr,
        players_in_game: usize,
        shared: &mut Shared,
    ) -> Verification {
        let Stage::Verifying(profile) = &self.stage else {
            return Verification::Unchanged;
        };
        match shared.players.can_login(
            address,
            profile,
            shared.properties.white_list,
        ) {
            Ok(Some(reason)) => return Verification::Refused(reason),
            Ok(None) => {}
            Err(exception) => return Verification::Failed(exception),
        }
        Verification::Accepted(profile.id, shared.players.full_for(profile.id, players_in_game))
    }

    pub fn wait_for_duplicates(&mut self) {
        self.stage = match mem::take(&mut self.stage) {
            Stage::Verifying(profile) => Stage::WaitingForDuplicates(profile),
            stage => stage,
        };
    }

    pub fn waiting_for(&self) -> Option<u128> {
        match &self.stage {
            Stage::WaitingForDuplicates(profile) => Some(profile.id),
            _ => None,
        }
    }

    pub fn count_tick(&mut self, shared: &Shared) -> Option<Component> {
        let ticks = self.ticks;
        self.ticks += 1;
        (ticks == shared.settings.max_login_ticks)
            .then(|| translatable("multiplayer.disconnect.slow_login"))
    }
}

impl Game {
    pub(super) fn setup_login_compression(&mut self, id: super::ConnectionId) {
        let threshold = self.shared.settings.compression_threshold;
        if requested_compression(threshold).is_none() {
            return;
        }
        let channel = self.peers[&id].link.channel.clone();
        let threshold = if self.plugins.is_some() {
            self.with_plugins(|plugins, game| plugins.login_compression(game, &channel, threshold))
        } else {
            Some(threshold)
        };
        if let Some(threshold) = threshold
            && let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Login(login) = &mut peer.listener
        {
            login.compression = requested_compression(threshold);
            let _ = peer
                .commands
                .send(Command::Send(setup_compression(threshold)));
        }
    }

    pub(super) fn finish_login(&mut self, id: super::ConnectionId) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Login(login) = &mut peer.listener else {
            return;
        };
        let profile = match mem::take(&mut login.stage) {
            Stage::Verifying(profile) | Stage::WaitingForDuplicates(profile) => profile,
            stage => {
                login.stage = stage;
                return;
            }
        };
        let channel = peer.link.channel.clone();
        let commands = peer.commands.clone();
        let compression = login.compression;
        let session = self.shared.session_id();
        let options = if compression.is_some() {
            COMPRESSION
        } else {
            0
        };
        let finished = if self.plugins.is_some() {
            self.with_plugins(|plugins, game| {
                plugins.login_finished(
                    game,
                    &channel,
                    (profile.id, &profile.name, &profile.properties),
                    session,
                    options,
                )
            })
        } else {
            login_finished(
                profile.id,
                &profile.name,
                &profile.properties,
                session,
                options,
            )
            .ok()
        };
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Login(login) = &mut peer.listener
        {
            login.stage = Stage::Switching(profile);
            if let Some(packet) = finished {
                let _ = commands.send(Command::FinishLogin(packet, compression));
            }
        }
    }
}
