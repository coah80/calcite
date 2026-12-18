mod v26_3;

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::configuration::serverbound as configuration_in;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::play::{self, Position};
use calcite_protocol::{Reader, login};

use crate::{Client, Event};

const PROTOCOL_26_4: i32 = 778;

#[derive(Clone, Copy)]
enum State {
    Login,
    Configuration,
    Play,
}

pub struct Session {
    pub client: Client,
    pub profile: Option<(u128, String)>,
    state: State,
    protocol: i32,
    view_distance: i8,
    chunks_per_tick: f32,
}

impl Session {
    pub fn login(address: SocketAddr, name: &str, view_distance: i8, chunks_per_tick: f32) -> Result<Self, String> {
        Self::login_protocol(address,name,view_distance,chunks_per_tick,PROTOCOL_VERSION)
    }

    pub fn login_protocol(address:SocketAddr,name:&str,view_distance:i8,chunks_per_tick:f32,protocol:i32)->Result<Self,String>{
        Self::login_host(address,name,view_distance,chunks_per_tick,protocol,"localhost".into())
    }

    pub fn login_host(address:SocketAddr,name:&str,view_distance:i8,chunks_per_tick:f32,protocol:i32,host:String)->Result<Self,String>{
        if !matches!(protocol,PROTOCOL_VERSION|PROTOCOL_26_4|v26_3::PROTOCOL){return Err(format!("unsupported client protocol {protocol}"));}
        let client = Client::connect(address).map_err(|error| error.to_string())?;
        let mut session = Self { client, profile: None, state: State::Login, protocol, view_distance, chunks_per_tick };
        let intention = Intention { protocol_version: protocol, host, port: address.port(), intent: Intent::Login };
        session.send(&intention.encode().map_err(|error| format!("{error:?}"))?)?;
        session.send(&login::hello(name, 0).map_err(|error| format!("{error:?}"))?)?;
        Ok(session)
    }

    pub fn send(&mut self, packet: &[u8]) -> Result<(), String> {
        let translated;
        let packet=if self.protocol==v26_3::PROTOCOL&&!matches!(self.state,State::Login){
            translated=v26_3::serverbound(self.state,packet)?;
            &translated
        }else{packet};
        self.client.send(packet).map_err(|error| error.to_string())
    }

    pub fn poll(&mut self, quiet: Duration) -> Result<Option<Vec<u8>>, String> {
        let packet = match self.client.next(quiet).map_err(|error| error.to_string())? {
            Event::Packet(packet) => packet,
            Event::Quiet => return Ok(None),
            other => return Err(format!("{other:?}")),
        };
        let packet=if self.protocol==v26_3::PROTOCOL&&!matches!(self.state,State::Login){
            let Some(packet)=v26_3::clientbound(self.state,&packet)?else{return Ok(None);};
            packet
        }else{packet};
        let mut reader = Reader::new(&packet);
        let id = reader.varint().map_err(|error| format!("{error:?}"))?;
        match (self.state, id) {
            (State::Login, login_out::SETUP_COMPRESSION) => {
                let threshold = reader.varint().map_err(|error| format!("{error:?}"))?;
                self.client.setup_compression(usize::try_from(threshold).unwrap_or(0));
                if self.protocol==v26_3::PROTOCOL{self.client.activate_compression();}
            }
            (State::Login, login_out::LOGIN_FINISHED) => {
                let id = reader.uuid().map_err(|error| format!("{error:?}"))?;
                let name = reader.utf(16).map_err(|error| format!("{error:?}"))?;
                self.profile = Some((id, name));
                self.client.finish_login(&packet).map_err(|error| error.to_string())?;
                self.state = State::Configuration;
                self.send(&configuration::client_information(&information(self.view_distance)).map_err(|error| format!("{error:?}"))?)?;
            }
            (State::Login, login_out::LOGIN_DISCONNECT) | (State::Configuration, configuration_out::DISCONNECT) | (State::Play, play_out::DISCONNECT) => {
                return Err(format!("kicked {}", String::from_utf8_lossy(&packet[1..])));
            }
            (State::Configuration, configuration_out::KEEP_ALIVE) => {
                let challenge = reader.i64().map_err(|error| format!("{error:?}"))?;
                self.send(&configuration::keep_alive_reply(challenge))?;
            }
            (State::Configuration, configuration_out::PING) => {
                let mut reply = vec![configuration_in::PONG as u8];
                reply.extend_from_slice(&reader.i32().map_err(|error| format!("{error:?}"))?.to_be_bytes());
                self.send(&reply)?;
            }
            (State::Configuration, configuration_out::SELECT_KNOWN_PACKS) => {
                let mut reply = if self.protocol!=PROTOCOL_VERSION{vec![0,0]}else{packet.clone()};
                reply[0] = configuration_in::SELECT_KNOWN_PACKS as u8;
                self.send(&reply)?;
            }
            (State::Configuration, configuration_out::FINISH_CONFIGURATION) => {
                self.send(&configuration::finish_configuration_reply())?;
                self.state = State::Play;
            }
            (State::Play, play_out::KEEP_ALIVE) => {
                let challenge = reader.i64().map_err(|error| format!("{error:?}"))?;
                self.send(&play::keep_alive_reply(challenge))?;
            }
            (State::Play, play_out::CHUNK_BATCH_FINISHED) => {
                self.send(&play::chunk_batch_received(self.chunks_per_tick))?;
            }
            (State::Play, _) => return Ok(Some(packet)),
            _ => {}
        }
        Ok(None)
    }
}

fn information(view_distance: i8) -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: 0x7f,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

pub fn teleport(reader: &mut Reader) -> Option<(i32, Position)> {
    let id = reader.varint().ok()?;
    let mut values = [0.0; 6];
    for value in &mut values {
        *value = reader.f64().ok()?;
    }
    let (yaw, pitch, relatives) = (reader.f32().ok()?, reader.f32().ok()?, reader.i32().ok()?);
    Some((id, Position { x: values[0], y: values[1], z: values[2], yaw, pitch, relatives }))
}

pub fn teleported(earlier: Option<&Position>, reader: &mut Reader) -> Option<(i32, Position)> {
    let (id, position) = teleport(reader)?;
    let base = earlier.map_or(Position { x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, relatives: 0 }, |earlier| Position { x: earlier.x, y: earlier.y, z: earlier.z, yaw: earlier.yaw, pitch: earlier.pitch, relatives: 0 });
    let pick = |bit: i32, base: f64, value: f64| if position.relatives & (1 << bit) != 0 { base + value } else { value };
    Some((id, Position {
        x: pick(0, base.x, position.x),
        y: pick(1, base.y, position.y),
        z: pick(2, base.z, position.z),
        yaw: pick(3, base.yaw.into(), position.yaw.into()) as f32,
        pitch: pick(4, base.pitch.into(), position.pitch.into()) as f32,
        relatives: 0,
    }))
}
