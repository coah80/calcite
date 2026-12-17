use calcite_data::PROTOCOL_VERSION;
use calcite_protocol::Component;
use calcite_protocol::crypto::Cipher;
use calcite_protocol::login::{self, ENCRYPTION, SERVER_NAME, Serverbound};
use calcite_protocol::session_keys::{PeerKey, SERVER_SIDE, SIGNATURE_BYTES, SessionInfo, SessionKeys, StreamIvs, stream_ivs};

use super::authenticator::{self, Login};
use super::{Connection, Flow, Phase, PendingEncryption};
use crate::log;
use crate::messages::{Event, Profile, valid_player_name};
use crate::session_keys::Exchange;

const PROTOCOL_ERROR: &str = "Protocol error";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    Hello,
    Key,
    Authenticating,
    ApplyingEncryption,
    Verifying,
    Switching,
}

impl Connection<'_> {
    pub(super) fn receive_login(&mut self, packet: &[u8], state: LoginState) -> Flow {
        let packet = match Serverbound::decode(packet) {
            Ok(packet) => packet,
            Err(error) => return self.fail(&error.java_message()),
        };
        match packet {
            Serverbound::Hello { name, .. } => self.hello(name, state),
            Serverbound::Key { key, signature } if state == LoginState::Key => {
                self.key(&key, &signature)
            }
            Serverbound::Key { .. } => self.fail(&illegal_state("Unexpected key packet")),
            Serverbound::OptionsApplied if state == LoginState::ApplyingEncryption => {
                self.options_applied()
            }
            Serverbound::OptionsApplied => {
                self.fail(&illegal_state("Unexpected acknowledgement packet"))
            }
            Serverbound::CustomQueryAnswer | Serverbound::CookieResponse => {
                let reason = unexpected_query();
                log::info_from(
                    &log::network_thread(self.id),
                    &format!("Disconnecting {}: {}", self.user_name(), reason.plain_text()),
                );
                self.disconnect(&reason)
            }
            Serverbound::LoginAcknowledged => {
                self.enable_compression();
                if state == LoginState::Switching {
                    self.start_configuration()
                } else {
                    self.fail(&illegal_state("Unexpected login acknowledgement packet"))
                }
            }
        }
    }

    pub(super) fn user_name(&self) -> String {
        let address = log::loggable_address(self.address, self.state.log_ips);
        match &self.requested_name {
            Some(name) => format!("{name} ({address})"),
            None => address,
        }
    }

    pub(super) fn plugin_login(&mut self, action: calcite_plugins::LoginAction) -> Flow {
        match action {
            calcite_plugins::LoginAction::Disconnect(reason) => self.disconnect(&Component::Text(reason)),
            calcite_plugins::LoginAction::Verify { id, name, properties } => {
                if name.is_empty() || login::login_finished(id,&name,&properties,0,0).is_err() {
                    return self.fail(&illegal_state("Invalid login profile"));
                }
                if self.request_profile(&name) == Flow::Close { return Flow::Close; }
                self.verify_profile(Profile { id, name, properties })
            }
        }
    }

    fn request_profile(&mut self, name: &str) -> Flow {
        self.link.channel.end_initial_packet();
        if !valid_player_name(name) {
            return self.fail(&illegal_state("Invalid characters in username"));
        }
        self.requested_name = Some(name.to_owned());
        self.notify(Event::Hello { id: self.id, name: name.to_owned() })
    }

    fn hello(&mut self, name: String, state: LoginState) -> Flow {
        if state != LoginState::Hello {
            return self.fail(&illegal_state("Unexpected hello packet"));
        }
        if self.request_profile(&name) == Flow::Close
        {
            return Flow::Close;
        }
        if self.state.online_mode {
            let exchange = self.state.keys.exchange();
            self.phase = Phase::Login(LoginState::Key);
            let request = login::key_request(exchange.salt, SERVER_NAME, exchange.pair.public(), true);
            self.exchange = Some(exchange);
            self.send(&request);
            return Flow::Continue;
        }
        self.verify_profile(Profile::offline(name))
    }

    fn verify_profile(&mut self, profile: Profile) -> Flow {
        self.phase = Phase::Login(LoginState::Verifying);
        self.notify(Event::Verified { id: self.id, profile })
    }

    fn key(&mut self, key: &PeerKey, signature: &[u8; SIGNATURE_BYTES]) -> Flow {
        let Some(name) = self.requested_name.clone() else {
            return Flow::Close;
        };
        let Some((keys, ivs)) = self.exchange.take().and_then(|exchange| verified_keys(&exchange, &name, key, signature, self.id)) else {
            return self.fail(&illegal_state(PROTOCOL_ERROR));
        };
        self.phase = Phase::Login(LoginState::Authenticating);
        let server_id = keys.authentication_digest();
        self.pending = Some(PendingEncryption { keys, ivs, profile: None });
        let Some(commands) = self.commands.clone() else {
            return Flow::Close;
        };
        let login = Login {
            name,
            user_name: self.user_name(),
            server_id,
            ip: self
                .state
                .prevent_proxy_connections
                .then(|| self.address.ip()),
        };
        match authenticator::spawn(login, self.state, commands) {
            Ok(()) => Flow::Continue,
            Err(error) => self.fail(&format!("java.lang.OutOfMemoryError: {error}")),
        }
    }

    pub(super) fn apply_encryption(&mut self, profile: Profile) -> Flow {
        let Some(pending) = &mut self.pending else {
            return Flow::Continue;
        };
        pending.profile = Some(profile);
        self.phase = Phase::Login(LoginState::ApplyingEncryption);
        self.send(&login::apply_options(ENCRYPTION));
        Flow::Continue
    }

    fn options_applied(&mut self) -> Flow {
        let Some(PendingEncryption { keys, ivs, profile: Some(profile) }) = self.pending.take() else {
            return self.fail(&illegal_state(PROTOCOL_ERROR));
        };
        self.cipher = Some(Cipher::new(
            &keys.inbound_key(SERVER_SIDE),
            &ivs.client_to_server,
            &keys.outbound_key(SERVER_SIDE),
            &ivs.server_to_client,
        ));
        self.verify_profile(profile)
    }

    fn start_configuration(&mut self) -> Flow {
        self.phase = Phase::Configuration;
        let state = self.state;
        for packet in &state.sync.start {
            self.send(packet);
        }
        self.notify(Event::ConfigurationStarted {
            id: self.id,
            at: crate::clock::Moment::now(),
        })
    }
}

fn verified_keys(
    exchange: &Exchange,
    name: &str,
    key: &PeerKey,
    signature: &[u8; SIGNATURE_BYTES],
    connection: u64,
) -> Option<(SessionKeys, StreamIvs)> {
    let info = SessionInfo {
        protocol: PROTOCOL_VERSION,
        salt: exchange.salt,
        authenticate: true,
    };
    let keys = exchange.pair.session_keys(info, SERVER_SIDE, SERVER_NAME, name, key)?;
    let digest = keys.integrity_digest();
    if digest != *signature {
        log::warn_from(&log::network_thread(connection), "Signature mismatch, potential tampering detected!");
        return None;
    }
    Some((keys, stream_ivs(&digest)))
}

pub(super) fn illegal_state(message: &str) -> String {
    format!("java.lang.IllegalStateException: {message}")
}

pub(super) fn unexpected_query() -> Component {
    Component::translatable(
        "multiplayer.disconnect.unexpected_query_response",
        Vec::new(),
    )
}
