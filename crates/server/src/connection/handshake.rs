use calcite_data::{PROTOCOL_VERSION, VERSION_NAME};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::{Component, login, status};

use super::login::LoginState;
use super::{Connection, Flow, Phase};
use crate::messages::Event;

const FIRST_MODERN_PROTOCOL: i32 = 754;

impl Connection<'_> {
    pub(super) fn receive_handshake(&mut self, packet: &[u8]) -> Flow {
        match Intention::decode(packet) {
            Ok(intention) => self.begin(&intention),
            Err(_) => Flow::Close,
        }
    }

    pub(super) fn receive_status(&mut self, packet: &[u8]) -> Flow {
        match status::Serverbound::decode(packet) {
            Ok(status::Serverbound::StatusRequest) => {
                let Phase::Status{requested,query}=&mut self.phase else{return Flow::Close;};
                if std::mem::replace(requested,true){return Flow::Close;}
                if let Some(query)=query.take(){
                    let (reply,rx)=tokio::sync::oneshot::channel();
                    let Some(request)=self.state.replies.request(*query,reply)else{return Flow::Close;};
                    if self.state.events.send(Event::Status(Box::new(request))).is_err(){return Flow::Close;}
                    self.status=Some(rx);
                    return Flow::Continue;
                }
                match &self.state.replies.current().status {
                    Some(reply) => self.queue_status(reply),
                    None => Flow::Close,
                }
            }
            Ok(status::Serverbound::PingRequest(time)) => {
                self.send(&status::pong_response(time));
                Flow::Close
            }
            _ => Flow::Close,
        }
    }

    fn accepts(&self, intention: &Intention) -> bool {
        self.state.accepts_connection(Some(&intention.host)).unwrap_or(false)
    }

    fn begin(&mut self, intention: &Intention) -> Flow {
        if !self.accepts(intention) {
            return Flow::Close;
        }
        match intention.intent {
            Intent::Status if self.state.live.replies_to_status() => {
                let query=self.state.replies.watched().then(||Box::new(calcite_plugins::PingQuery{
                    address:self.address,
                    host:intention.host.clone(),
                    port:intention.port,
                    protocol:intention.protocol_version,
                }));
                self.link.channel.end_initial_packet();
                self.phase = Phase::Status { requested: false, query };
                Flow::Continue
            }
            Intent::Status => Flow::Close,
            Intent::Transfer if !self.state.live.accepts_transfers() => {
                self.refuse("multiplayer.disconnect.transfers_disabled", Vec::new())
            }
            Intent::Login | Intent::Transfer => {
                let version = intention.protocol_version;
                if version == PROTOCOL_VERSION {
                    return self.start_login(intention);
                }
                let key = if version < FIRST_MODERN_PROTOCOL {
                    "multiplayer.disconnect.outdated_client"
                } else {
                    "multiplayer.disconnect.incompatible"
                };
                self.refuse(key, vec![Component::Text(VERSION_NAME.to_owned())])
            }
        }
    }

    fn start_login(&mut self, intention: &Intention) -> Flow {
        self.link.channel.enter_hello();
        self.address = self.link.channel.address();
        self.phase = Phase::Login(LoginState::Hello);
        let Some(commands) = self.commands.clone() else {
            return Flow::Close;
        };
        self.joined = true;
        self.notify(Event::LoginStarted {
            id: self.id,
            address: self.address,
            commands,
            link: std::sync::Arc::clone(&self.link),
            transferred: intention.intent == Intent::Transfer,
            hostname: format!("{}:{}", intention.host, intention.port).into_boxed_str(),
        })
    }

    fn refuse(&mut self, key: &'static str, args: Vec<Component>) -> Flow {
        let reason = Component::translatable(key, args);
        self.send(&login::login_disconnect(&reason).expect("refusal reasons are short"));
        Flow::Close
    }
}
