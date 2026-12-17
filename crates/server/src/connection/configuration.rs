use calcite_protocol::configuration::Serverbound;
use calcite_protocol::custom_payload::Payload;

use super::login::unexpected_query;
use super::{Connection, Flow, Phase};
use crate::messages::Event;

impl Connection<'_> {
    pub(super) fn receive_configuration(&mut self, packet: &[u8]) -> Flow {
        let packet = match Serverbound::decode(packet) {
            Ok(packet) => packet,
            Err(error) => return self.fail(&error.java_message()),
        };
        match packet {
            Serverbound::CookieResponse => self.disconnect(&unexpected_query()),
            Serverbound::CustomPayload(Payload::Plugin { .. })
            | Serverbound::Pong
            | Serverbound::CustomClickAction => Flow::Continue,
            packet => {
                if packet == Serverbound::FinishConfiguration {
                    self.phase = Phase::Play;
                    self.link.channel.enter_play();
                }
                self.notify(Event::Configuration {
                    id: self.id,
                    packet,
                })
            }
        }
    }
}
