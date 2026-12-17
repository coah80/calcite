use super::{Data, Execution, Fault, Member, PacketChannel, Result, Value, arg, closed};
use crate::api::login::PRE;
use crate::channel::{Inbound, LoginAction};
use crate::{Login, Plugins};
use calcite_protocol::{
    handshake::{Intent, Intention},
    login,
};
use std::net::SocketAddr;

pub(in crate::api) const LISTENER: &str =
    "net/minecraft/server/network/ServerLoginPacketListenerImpl";
pub(in crate::api) const INTENTION: &str =
    "net/minecraft/network/protocol/handshake/ClientIntentionPacket";
pub(in crate::api) const HELLO: &str =
    "net/minecraft/network/protocol/login/ServerboundHelloPacket";
const INTENT: &str = "net/minecraft/network/protocol/handshake/ClientIntent";

pub(super) fn native(class: &str) -> bool {
    matches!(class, INTENTION | HELLO | LISTENER)
}

fn invalid() -> Fault {
    Fault::new(
        "io/netty/handler/codec/EncoderException",
        "invalid login packet",
    )
}

impl Plugins {
    pub(in crate::api) fn pre_login_checked(&self, id: u128) -> bool {
        let channels = &self.bindings.channels;
        let Some(channel) = channels.active.get(&channels.token(id)) else {
            return false;
        };
        let listener = self.heap.field(channel.network, "packetListener");
        let checked = self.heap.field(listener, "checkedProfile");
        checked != Value::Null && checked == self.heap.field(listener, "resolvedUserProfile")
    }
}

impl Execution<'_> {
    pub(in crate::api) fn connection_address(
        &mut self,
        network: Value,
        write: Option<Value>,
    ) -> Result<Value> {
        let channel = self.vm.bindings.channels.channel(self.id(network)?)?;
        let Some(endpoint) = channel.endpoint.as_ref() else {
            return Ok(Value::Null);
        };
        if let Some(value) = write {
            let host = self
                .text(self.field(self.field(value, "host"), "ip"))?
                .parse()
                .map_err(|_| invalid())?;
            let port = u16::try_from(self.field(value, "port").int()?).map_err(|_| invalid())?;
            endpoint.set_address(SocketAddr::new(host, port));
            return Ok(value);
        }
        self.socket_address(endpoint.address())
    }

    fn populate_initial(&mut self, packet: Value, args: &[Value]) -> Result<()> {
        let names: &[&str] = if self.vm.heap.class(packet)? == INTENTION {
            &["protocolVersion", "hostName", "port", "intention"]
        } else {
            &["name", "profileId"]
        };
        if names.len() != args.len() {
            return Err(invalid());
        }
        for (key, &value) in names.iter().zip(args) {
            self.put(packet, key, value)?;
        }
        Ok(())
    }

    pub(super) fn initial_packet(
        &mut self,
        endpoint: &PacketChannel,
        phase: Inbound,
        bytes: &[u8],
    ) -> Result<Option<Value>> {
        let network = self.vm.bindings.channels.channel(endpoint.token)?.network;
        match phase {
            Inbound::Handshake => {
                let Ok(packet) = Intention::decode(bytes) else {
                    return Ok(None);
                };
                endpoint.suspend_reads();
                let host = self.string(packet.host)?;
                let intent = self.enum_value(
                    INTENT,
                    match packet.intent {
                        Intent::Status => "STATUS",
                        Intent::Login => "LOGIN",
                        Intent::Transfer => "TRANSFER",
                    },
                )?;
                let value = self.new_object(INTENTION)?;
                self.populate_initial(
                    value,
                    &[
                        Value::Int(packet.protocol_version),
                        host,
                        Value::Int(packet.port.into()),
                        intent,
                    ],
                )?;
                Ok(Some(value))
            }
            Inbound::Hello => {
                let Ok(login::Serverbound::Hello { name, profile_id }) =
                    login::Serverbound::decode(bytes)
                else {
                    return Ok(None);
                };
                let listener = self.allocate(LISTENER, Data::Id(endpoint.token))?;
                self.put(listener, "connection", network)?;
                self.put(network, "packetListener", listener)?;
                let value = self.new_object(HELLO)?;
                let name = self.string(name)?;
                let uuid = self.uuid(profile_id)?;
                self.populate_initial(value, &[name, uuid])?;
                Ok(Some(value))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn initial_bytes(&mut self, token: u128, packet: Value) -> Result<Option<Vec<u8>>> {
        let field = |name| self.field(packet, name);
        let bytes = match self.vm.heap.class(packet)? {
            INTENTION => Intention {
                protocol_version: field("protocolVersion").int()?,
                host: self.text(field("hostName"))?.to_owned(),
                port: u16::try_from(field("port").int()?).map_err(|_| invalid())?,
                intent: match self.text(field("intention"))? {
                    "STATUS" => Intent::Status,
                    "LOGIN" => Intent::Login,
                    "TRANSFER" => Intent::Transfer,
                    _ => return Err(invalid()),
                },
            }
            .encode(),
            HELLO => login::hello(self.text(field("name"))?, self.id(field("profileId"))?),
            _ => return Ok(None),
        };
        let bytes = bytes.map_err(|_| invalid())?;
        if self.vm.heap.class(packet)? == INTENTION {
            let network = self.vm.bindings.channels.channel(token)?.network;
            self.put(network, "handshake", packet)?;
        }
        Ok(Some(bytes))
    }

    pub(super) fn login_packet_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        if m.class != LISTENER {
            return Ok(Some(match m.name {
                "<init>" => {
                    self.populate_initial(this, args)?;
                    Value::Null
                }
                "protocolVersion" | "hostName" | "port" | "intention" | "name" | "profileId" => {
                    self.field(this, m.name)
                }
                "isTerminal" => (m.class == INTENTION).into(),
                _ => return Ok(None),
            }));
        }
        let network = self.field(this, "connection");
        let endpoint = self
            .vm
            .bindings
            .channels
            .channel(self.id(network)?)?
            .endpoint
            .clone()
            .ok_or_else(closed)?;
        let action = match m.name {
            "disconnect" => LoginAction::Disconnect(self.text(arg(args, 0)?)?.to_owned()),
            "callPlayerPreLoginEvents" => {
                let profile = arg(args, 0)?;
                if self.vm.listens(PRE) {
                    let handshake = self.field(network, "handshake");
                    let hostname = format!(
                        "{}:{}",
                        self.text(self.field(handshake, "hostName"))?,
                        self.field(handshake, "port").int()?
                    );
                    let name = self.text(self.field(profile, "name"))?.to_owned();
                    let login = Login {
                        id: self.id(self.field(profile, "id"))?,
                        name: &name,
                        address: endpoint.address(),
                        hostname: &hostname,
                        transferred: self.text(self.field(handshake, "intention"))? == "TRANSFER",
                        spawn: None,
                    };
                    let event = self.new_object(PRE)?;
                    let background = self.background;
                    let result = self.login_event(event, PRE, &login);
                    self.background = background;
                    if let Some(reason) =
                        result?.ok_or_else(|| Fault::invalid("pre-login event failed"))?
                    {
                        if !endpoint.decide_login(LoginAction::Disconnect(reason.text().to_owned()))
                        {
                            return Err(closed());
                        }
                        self.put(this, "disconnected", true.into())?;
                        return Ok(Some(Value::Null));
                    }
                }
                self.put(this, "checkedProfile", profile)?;
                return Ok(Some(profile));
            }
            "startOfflineClientVerification" => {
                if self.field(this, "disconnected").truth() {
                    return Ok(Some(Value::Null));
                }
                let profile = arg(args, 0)?;
                self.put(this, "resolvedUserProfile", profile)?;
                LoginAction::Verify {
                    id: self.id(self.field(profile, "id"))?,
                    name: self.text(self.field(profile, "name"))?.to_owned(),
                    properties: self.profile_values(profile)?,
                }
            }
            _ => return Ok(None),
        };
        if !endpoint.decide_login(action) {
            return Err(Fault::new(
                "java/lang/IllegalStateException",
                "login already decided",
            ));
        }
        Ok(Some(Value::Null))
    }
}
