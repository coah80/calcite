use std::collections::{BTreeSet, HashMap};

use super::keys::valid;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Plugins, Sender, Server};

pub(super) const MESSENGER: &str = "org/bukkit/plugin/messaging/Messenger";
pub(super) const STANDARD: &str = "org/bukkit/plugin/messaging/StandardMessenger";
pub(super) const REGISTRATION: &str = "org/bukkit/plugin/messaging/PluginMessageListenerRegistration";
const REGISTER: &str = "minecraft:register";
const UNREGISTER: &str = "minecraft:unregister";
const MAX_CHANNELS: usize = 128;
pub(super) const MAX_PAYLOAD: usize = 1_048_576;

pub(super) fn wire(channel: &str) -> &str {
    if channel == "BungeeCord" { "bungeecord:main" } else { channel }
}

pub(super) fn logical(channel: &str) -> &str {
    if channel == "bungeecord:main" { "BungeeCord" } else { channel }
}

pub(super) fn valid_channel(name: &str) -> bool {
    name.len() <= 64 && wire(name).split_once(':').is_some_and(|(ns, path)| valid(ns, false) && valid(path, true))
}

fn reserved(name: &str) -> bool {
    name.starts_with("minecraft:") && name != "minecraft:brand"
}

#[derive(Default)]
pub(super) struct Channels {
    outgoing: BTreeSet<(usize, String)>,
    pub(super) proxy:BTreeSet<(usize,String)>,
    incoming: Vec<Registration>,
    players: HashMap<u128, BTreeSet<String>>,
}

struct Registration {
    owner: usize,
    name: String,
    listener: Value,
    object: Value,
}

impl Channels {
    pub(super) fn remove(&mut self, owner: usize) {
        self.outgoing.retain(|(id, _)| *id != owner);
        self.proxy.retain(|(id,_)|*id!=owner);
        self.incoming.retain(|r| r.owner != owner);
    }

    pub(super) fn disconnect(&mut self, player: u128) {
        self.players.remove(&player);
    }

    pub(super) fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.incoming.iter().map(|r| r.object));
    }

    fn change(&mut self,player:u128,name:&str,add:bool)->Option<&'static str>{
        let set=self.players.entry(player).or_default();
        if add{
            (set.len()<MAX_CHANNELS&&set.insert(name.into())).then_some("org/bukkit/event/player/PlayerRegisterChannelEvent")
        }else{
            set.remove(name).then_some("org/bukkit/event/player/PlayerUnregisterChannelEvent")
        }
    }

    fn listeners(&self, channel: &str) -> Vec<(usize, Value)> {
        self.incoming.iter().filter(|r| r.name == channel).map(|r| (r.owner, r.listener)).collect()
    }
}

impl Plugins {
    pub(super) fn announce_channels(&self, server: &mut dyn Server, player: u128) {
        let channels=&self.bindings.messaging;
        let names: BTreeSet<_> = channels.incoming.iter().map(|r| wire(&r.name))
            .chain(channels.proxy.iter().map(|(_,name)|wire(name))).collect();
        if !names.is_empty() {
            let payload = names.into_iter().collect::<Vec<_>>().join("\0");
            server.plugin_message(player, REGISTER, payload.as_bytes());
        }
    }

    pub fn plugin_message(&mut self, server: &mut dyn Server, player: u128, channel: &str, bytes: &[u8]) {
        if matches!(channel, REGISTER | UNREGISTER) {
            let Ok(data) = std::str::from_utf8(bytes) else { return };
            for name in data.split('\0').map(logical).filter(|name| valid_channel(name)) {
                if let Some(event)=self.bindings.messaging.change(player,name,channel==REGISTER){
                    self.event(server,event,|exec,event|exec.channel_notice(event,player,name));
                }
            }
        } else {
            let name = logical(channel);
            if bytes.len()>MAX_PAYLOAD||!valid_channel(name)||!self.forward_client_message(server,player,name,bytes){return;}
            for (owner, listener) in self.bindings.messaging.listeners(name) {
                if !self.plugins[owner].enabled { continue; }
                self.attempt(Some(server), owner, "plugin message", |exec| {
                    let source = exec.sender(Sender::Player(player))?;
                    let data = exec.allocate("[B", Data::Bytes(bytes.to_vec()))?;
                    exec.receive_message(listener, name, source, data)
                });
            }
        }
    }
}

impl Execution<'_> {
    fn channel_notice(&mut self,event:Value,player:u128,name:&str)->Result<()>{
        let source=self.sender(Sender::Player(player))?;
        let channel=self.string(name)?;
        self.put(event,"player",source)?;
        self.put(event,"channel",channel)?;
        self.fire(event)
    }

    fn receive_message(&mut self, listener: Value, name: &str, source: Value, data: Value) -> Result<()> {
        let channel = self.string(name)?;
        self.virtual_call(listener, "onPluginMessageReceived",
            "(Ljava/lang/String;Lorg/bukkit/entity/Player;[B)V", &[channel, source, data])?;
        Ok(())
    }

    pub(super) fn deliver_backend(&mut self,name:&str,source:Value,data:Value)->Result<()>{
        if self.bytes(data)?.len()>MAX_PAYLOAD{return Err(Fault::new("org/bukkit/plugin/messaging/MessageTooLargeException",name));}
        for (owner,listener) in self.vm.bindings.messaging.listeners(name){
            if !self.vm.plugins[owner].enabled{continue;}
            self.as_plugin(owner,|exec|exec.receive_message(listener,name,source,data))?;
        }
        Ok(())
    }

    pub(super) fn messaging(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (super::PLAYER,"addChannel"|"removeChannel")=>{
                let player=self.id(this)?;
                let name=logical(self.text(first()?)?).to_owned();
                if !valid_channel(&name){return Err(Fault::new("java/lang/IllegalArgumentException",name));}
                if let Some(event)=self.vm.bindings.messaging.change(player,&name,m.name=="addChannel")&&self.vm.listens(event){
                    let event=self.new_object(event)?;
                    self.channel_notice(event,player,&name)?;
                }
                Null
            }
            (REGISTRATION, "getChannel") => self.field(this, "channel"),
            (REGISTRATION, "getPlugin") => self.field(this, "plugin"),
            (REGISTRATION, "getListener") => self.field(this, "listener"),
            (REGISTRATION, "isValid") | (MESSENGER | STANDARD, "isRegistrationValid") => {
                let reg = if m.class == REGISTRATION { this } else { first()? };
                self.vm.bindings.messaging.incoming.iter().any(|r| r.object == reg).into()
            }
            (_, "isReservedChannel") => reserved(self.text(first()?)?).into(),
            (STANDARD, "addToOutgoing") => {
                let owner = self.module(first()?);
                let name = logical(self.text(arg(args, 1)?)?).to_owned();
                self.vm.bindings.messaging.outgoing.insert((owner, name));
                Null
            }
            (_, "registerOutgoingPluginChannel" | "registerIncomingPluginChannel") => {
                let owner = self.module(first()?);
                let name = logical(self.text(arg(args, 1)?)?).to_owned();
                if !valid_channel(&name) { return Err(Fault::new("java/lang/IllegalArgumentException", name)); }
                if reserved(&name) {
                    return Err(Fault::new("org/bukkit/plugin/messaging/ReservedChannelException", name));
                }
                if m.name == "registerOutgoingPluginChannel" {
                    self.vm.bindings.messaging.outgoing.insert((owner, name));
                    Null
                } else {
                    let listener = arg(args, 2)?;
                    if self.vm.bindings.messaging.incoming.iter().any(|r| r.owner == owner && r.listener == listener && r.name == name) {
                        return Err(Fault::new("java/lang/IllegalArgumentException", "Already registered"));
                    }
                    let object = self.allocate(REGISTRATION, Data::Empty)?;
                    self.put(object, "channel", args[1])?;
                    self.put(object, "plugin", args[0])?;
                    self.put(object, "listener", listener)?;
                    self.vm.bindings.messaging.incoming.push(Registration { owner, name, listener, object });
                    object
                }
            }
            (_, "unregisterOutgoingPluginChannel" | "unregisterIncomingPluginChannel") => {
                let owner = self.module(first()?);
                let name = args.get(1).map(|&v| self.text(v).map(|s| logical(s).to_owned())).transpose()?;
                if m.name == "unregisterOutgoingPluginChannel" {
                    self.vm.bindings.messaging.outgoing.retain(|(id, channel)|
                        *id != owner || name.as_ref().is_some_and(|n| n != channel));
                } else {
                    self.vm.bindings.messaging.incoming.retain(|r|
                        r.owner != owner || name.as_ref().is_some_and(|n| n != &r.name)
                            || args.get(2).is_some_and(|&l| l != r.listener));
                }
                Null
            }
            (_, "getIncomingChannelRegistrations") => {
                let plugin = self.is_plugin(first()?);
                let name = args.get(usize::from(plugin)).map(|&v| self.text(v).map(logical)).transpose()?;
                let regs = self.vm.bindings.messaging.incoming.iter().filter(|r|
                    (!plugin || r.owner == self.module(args[0])) && name.is_none_or(|n| n == r.name))
                    .map(|r| r.object).collect();
                self.set(regs)?
            }
            (_, "getIncomingChannels" | "getOutgoingChannels" | "getListeningPluginChannels") => {
                let owner = args.first().map(|&v| self.module(v));
                let channels = &self.vm.bindings.messaging;
                let names: BTreeSet<String> = match m.name {
                    "getIncomingChannels" => channels.incoming.iter().filter(|r| owner.is_none_or(|id| id == r.owner))
                        .map(|r| r.name.clone()).collect(),
                    "getOutgoingChannels" => channels.outgoing.iter().filter(|(id, _)| owner.is_none_or(|o| o == *id))
                        .map(|(_, name)| name.clone()).collect(),
                    _ => {
                        let mut names:BTreeSet<_>=match self.as_sender(this) {
                            Some(Sender::Player(id)) => channels.players.get(&id).cloned().unwrap_or_default(),
                            _ => channels.players.values().flatten().cloned().collect(),
                        };
                        names.extend(channels.proxy.iter().map(|(_,name)|name.clone()));
                        names
                    },
                };
                let values = names.into_iter().map(|s| self.string(s)).collect::<Result<_>>()?;
                self.set(values)?
            }
            (_, "isIncomingChannelRegistered" | "isOutgoingChannelRegistered" | "sendPluginMessage") => {
                let owner = self.module(first()?);
                let name = logical(self.text(arg(args, 1)?)?).to_owned();
                let channels = &self.vm.bindings.messaging;
                let outgoing = channels.outgoing.contains(&(owner, name.clone()));
                match m.name {
                    "isIncomingChannelRegistered" => channels.incoming.iter().any(|r| r.owner == owner && r.name == name).into(),
                    "isOutgoingChannelRegistered" => outgoing.into(),
                    _ => {
                        if !outgoing {
                            return Err(Fault::new("org/bukkit/plugin/messaging/ChannelNotRegisteredException", name));
                        }
                        let data = self.bytes(arg(args, 2)?)?;
                        if data.len() > MAX_PAYLOAD {
                            return Err(Fault::new("org/bukkit/plugin/messaging/MessageTooLargeException", name));
                        }
                        let data = data.to_vec();
                        let players = match self.as_sender(this) {
                            Some(Sender::Player(id)) => vec![id],
                            _ => self.server()?.online(),
                        };
                        for player in players {
                            if !self.route_plugin_message(player,&name,&data,false)?{continue;}
                            if name=="BungeeCord"{
                                self.local_bungee(player,&data)?;
                            }else if self.vm.bindings.messaging.players.get(&player).is_some_and(|names|names.contains(&name)){
                                self.server_mut()?.plugin_message(player,wire(&name),&data);
                            }
                        }
                        Null
                    }
                }
            }
            (_, "dispatchIncomingMessage") => {
                let name = logical(self.text(arg(args, 1)?)?).to_owned();
                self.deliver_backend(&name,first()?,arg(args,2)?)?;
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
