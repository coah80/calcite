mod attributes;
mod inventory;
mod scoreboards;
pub(super) use scoreboards::PlayerBoards;
mod packets;
mod metadata;
mod profiles;
mod resource_packs;
pub(super) use resource_packs::ResourcePacks;
mod smp_api;
pub(crate) mod smp_events;
mod visibility;
pub(in crate::game) use visibility::HiddenEntities;
mod players;
mod combat;
mod projectile;
mod explosion;
pub(crate) mod world_events;
mod mob_death;
pub(super) use combat::PendingDeath;
mod movement;
mod worlds;
mod maps;
pub(super) use worlds::describe_block;
mod snapshot;
mod entity_data;
mod gameplay;

use std::path::Path;
use std::rc::Rc;

use calcite_nbt::Tag;
use calcite_plugins::{Change, Environment, Log, Message, Plugins, Sender, Server};

use calcite_protocol::custom_payload::Payload;

use super::{ConnectionId, Game, SystemChat, send};
pub(super) use calcite_plugins::message_tag as component;
use super::component::{Component, Decoding, decode, encode};

pub(super) fn message(value: &Component) -> Message {
    Message::from_tag(&encode(value))
}

pub(super) fn rich(value: &Message) -> Option<Component> {
    decode(&Decoding::new(), &component(value)).into_result().ok()
}
use super::commands::{CommandSource, Origin};
use crate::log;

pub(crate) fn bootstrap() -> Option<Box<Plugins>> {
    let environment = Environment {
        version: calcite_data::VERSION_NAME,
        protocol: calcite_data::PROTOCOL_VERSION,
        data_version: calcite_data::WORLD_VERSION,
        dye_color:|id,firework|if firework{calcite_data::firework_color(id)}else{calcite_data::dye_diffuse_color(id)},
        mix_dyes:calcite_items::mix_dyes,
        registry: |key| calcite_data::registry(key).map(|r| r.entries)
            .or_else(|| calcite_data::synchronized_entries(key)).unwrap_or_default(),
        entity_layout: metadata::layout,
        entity_fields: calcite_data::entity_data_fields,
        entity_traits: |id| (calcite_data::entity_lineage(id),calcite_data::entity_types()[id].summon),
        entry_id: calcite_data::entry_id,
        log: |level, line| match level {
            Log::Info => log::info(line),
            Log::Warn => log::warn(line),
            Log::Error => log::error(line),
        },
    };
    match Plugins::bootstrap(Path::new("plugins"), environment) {
        Ok(plugins) if !plugins.is_empty() => Some(Box::new(plugins)),
        Ok(_) => None,
        Err(error) => {
            log::error(&format!("Could not read plugins directory: {error}"));
            None
        }
    }
}

impl Game {
    fn plugin_source(&self, from: Sender) -> Option<Rc<CommandSource>> {
        match from {
            Sender::Console => Some(Rc::new(CommandSource::console(&self.shared.world))),
            Sender::Remote => Some(Rc::new(CommandSource::rcon(&self.shared.world))),
            Sender::Player(uuid) => self.player_by_uuid(uuid).and_then(|id| self.player_source(id)),
        }
    }

    fn update_plugin_hooks(&mut self,vm:&Plugins){
        self.shared.combat_hooks=vm.combat_hooks();
        self.shared.world.plugin_deaths=self.shared.combat_hooks.death;
        self.shared.block_hooks=vm.block_hooks();
        self.shared.inventory_hooks = vm.inventory_hooks();
        self.shared.world.plugin_pickups = self.shared.inventory_hooks.mob_pickup;
        for level in &mut self.shared.world.levels { level.plugin_events.watch(vm); }
        self.shared.status.watch(vm.handles_ping());
        self.shared.live.channel_listeners.store(vm.has_channel_listeners(),std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn load_plugins(&mut self, mut plugins: Option<Box<Plugins>>) {
        if let Some(vm) = plugins.as_mut() {
            self.load_plugin_spawns();
            vm.enable(self);
            self.plugin_deaths(vm);
            self.update_plugin_hooks(vm);
        }
        self.plugins = plugins;
    }

    pub(super) fn disable_plugins(&mut self) {
        for level in &mut self.shared.world.levels { level.plugin_events.unwatch(); }
        self.shared.combat_hooks=Default::default();
        self.shared.world.plugin_deaths=false;
        self.shared.world.plugin_pickups = false;
        self.shared.block_hooks=Default::default();
        self.shared.inventory_hooks = Default::default();
        self.shared.status.watch(false);
        self.shared.live.channel_listeners.store(false,std::sync::atomic::Ordering::Release);
        if let Some(mut plugins) = self.plugins.take() {
            plugins.disable(self);
        }
    }

    pub(super) fn with_plugins<T: Default>(&mut self, call: impl FnOnce(&mut Plugins, &mut Self) -> T) -> T {
        let Some(mut plugins) = self.plugins.take() else { return T::default() };
        let result = call(&mut plugins, self);
        if !self.pending_deaths.is_empty(){self.plugin_deaths(&mut plugins);}
        if !self.pending_anvils.is_empty() { self.prepare_anvils(&mut plugins); }
        for uuid in plugins.take_command_updates(){
            if let Some(id)=self.player_by_uuid(uuid){self.update_commands(&mut plugins,id,true);}
        }
        self.update_plugin_hooks(&plugins);
        self.plugin_boards.collect(&plugins);
        let removed=self.boss_bars.collect(&plugins);
        self.deliver_boss_bar_packets(removed);
        self.plugins = Some(plugins);
        result
    }

    pub(super) fn receive_plugin_message(&mut self, id: ConnectionId, payload: &Payload) {
        self.with_plugins(|plugins, game| {
            let Some(player) = game.player(id) else { return };
            let uuid = player.profile.id;
            match payload {
                Payload::Plugin { channel, data } => plugins.plugin_message(game, uuid, channel, data),
                Payload::Brand(brand) => {
                    let mut buffer = Vec::new();
                    if calcite_protocol::write_utf(&mut buffer, brand, 32767).is_ok() {
                        plugins.plugin_message(game, uuid, "minecraft:brand", &buffer);
                    }
                }
                Payload::ModList(_) => {}
            }
        });
    }

    pub(super) fn receive_custom_click(&mut self, id: ConnectionId, key: &str, payload: Option<&Tag>) {
        self.with_plugins(|plugins, game| {
            let Some(player) = game.player(id) else { return };
            let uuid = player.profile.id;
            plugins.custom_click(game, uuid, key, payload);
        });
    }

    pub(super) fn plugin_login(&mut self,id:ConnectionId,joining:&mut super::Joining)->Option<calcite_protocol::Component>{
        let peer=&self.peers[&id];
        let hostname=peer.hostname.clone();
        let mut login=calcite_plugins::Login{
            id:joining.profile.id,
            name:&joining.profile.name,
            address:peer.address,
            hostname:&hostname,
            transferred:peer.transferred,
            spawn:Some(calcite_plugins::Location{
                world:joining.spawn.level,
                position:joining.spawn.position,
                rotation:[joining.spawn.yaw,joining.spawn.pitch],
            }),
        };
        let channel=peer.link.channel.clone();
        self.with_plugins(|plugins,game|{
            plugins.attach_channel(login.id,channel);
            if let Some(location)=plugins.initial_spawn(game,&login,joining.spawn.saved.is_none()){
                joining.spawn.level=location.world;
                joining.spawn.position=location.position;
                [joining.spawn.yaw,joining.spawn.pitch]=location.rotation;
                login.spawn=Some(location);
            }
            plugins.player_login(game,login)
        })
            .map(|message|calcite_protocol::Component::Tag(component(&message)))
    }

    pub(super) fn plugin_notice(&mut self, uuid: u128, join: bool, original: Tag) -> Option<Tag> {
        let change = self.with_plugins(|plugins, game| {
            if !join {plugins.close_cookies(game,uuid);}
            plugins.player_notice(game, uuid, join, &calcite_protocol::plain_text(&original))
        });
        if !join{self.plugin_boards.forget(uuid);}
        match change {
            Change::Keep => Some(original),
            Change::Cancel => None,
            Change::Replace(text) => Some(component(&text)),
        }
    }

    pub(super) fn refresh_plugin_commands(&mut self,id:ConnectionId,send:bool){
        self.with_plugins(|plugins,game|game.update_commands(plugins,id,send));
    }

    fn update_commands(&mut self,plugins:&mut Plugins,id:ConnectionId,send:bool){
        use calcite_protocol::play;
        let Some(uuid)=self.player(id).map(|p|p.profile.id) else{return};
        let level=self.shared.players.op_level(uuid);
        let nodes = calcite_data::COMMAND_NODES;
        let roots = nodes[0].children;
        let mut access = vec![None; roots.iter().max().copied().unwrap_or(0) + 1];
        for &root in roots {
            let node = &nodes[root];
            access[root] = Some(plugins.vanilla_permission(self, uuid, node.name, level >= node.level));
        }
        let tree = calcite_data::command_tree(4,super::commands::enabled_features());
        let mut names = play::root_commands(tree).expect("generated command tree");
        let mut denied = Vec::new();
        names.retain(|(index,name)| {
            let allowed = super::commands::COMMANDS.tree.child(0,name).is_some_and(|id| access[id]==Some(true));
            if !allowed { denied.push(*index); }
            allowed
        });
        let (added,mut removed)=plugins.player_commands(self,uuid,&names);
        removed.extend(denied);
        if let Some(player)=self.player_mut(id){
            player.command_access = Some(access.into());
            player.plugin_commands=play::CommandChanges{added,removed};
        }
        if send && let (Some(player),Some(peer))=(self.player(id),self.peers.get(&id)){
            player.send_commands(&peer.commands,level);
        }
    }

    pub(super) fn plugin_sender(&self, origin: Origin) -> Option<Sender> {
        match origin {
            Origin::Console => Some(Sender::Console),
            Origin::Rcon => Some(Sender::Remote),
            Origin::Player(id) => Some(Sender::Player(self.player(id)?.profile.id)),
            _ => None,
        }
    }

    pub(super) fn plugin_command(&mut self, source: &super::commands::CommandSource, command: &str) -> bool {
        self.with_plugins(|plugins, game| {
            let Some(from) = game.plugin_sender(source.origin) else { return false };
            let target = source.entity.and_then(|target| game.view(target)).map(|view| view.uuid())
                .filter(|&id| from != Sender::Player(id))
                .map(|id| (id, calcite_plugins::Location { world:source.level, position:source.position, rotation:source.rotation }));
            plugins.command(game, from, command, target)
        })
    }
}

impl Server for Game {
    fn accept_local(&self, token: u128, remote: std::net::SocketAddr, stream: tokio::io::DuplexStream) -> std::io::Result<std::sync::Arc<calcite_plugins::PacketChannel>> {
        self.shared.live.accept_local(token, remote, stream)
    }

    fn save_players(&self){
        self.save_all_players();
    }

    fn shutdown(&mut self){
        self.stopping=true;
    }

    fn is_stopping(&self)->bool{self.stopping}

    fn reload_data(&mut self)->bool{
        let selected=self.packs.discover_new();
        self.reload_resources(selected)
    }
    fn resend_recipes(&self){self.send_reloaded_recipes();}
    fn next_entity_id(&mut self) -> i32 { self.shared.next_entity_id() }

    fn encode_entity_packet(&self, packet: calcite_plugins::EntityPacket) -> Option<Vec<u8>> {
        packets::encode(packet)
    }

    fn entity_packets(&mut self, viewer:u128, packets: Vec<calcite_plugins::EntityPacket>, bundle:bool) -> bool {
        self.send_entity_packets(viewer, packets, bundle)
    }

    fn plugin_message(&mut self, to: u128, channel: &str, data: &[u8]) {
        if let Some(peer) = self.player_by_uuid(to).and_then(|id| self.peers.get(&id))
            && let Ok(packet) = calcite_protocol::play::plugin_message(channel, data)
        {
            send(&peer.commands, packet);
        }
    }

    fn send(&mut self, to: Sender, text: &str) {
        self.send_rich(to, &Message::legacy(text, '§'), false);
    }

    fn send_rich(&mut self, to: Sender, text: &Message, overlay: bool) {
        let origin = match to {
            Sender::Console => Origin::Console,
            Sender::Remote => Origin::Rcon,
            Sender::Player(uuid) => {
                let Some(id) = self.player_by_uuid(uuid) else { return };
                Origin::Player(id)
            }
        };
        let message = component(text);
        if overlay && let Origin::Player(id) = origin {
            self.send_system_chat(id, &SystemChat::new(&message, true));
        } else {
            self.tell(origin, &message);
        }
    }

    fn send_title(&self,to:u128,update:&calcite_plugins::Title){
        use calcite_plugins::Title;
        use calcite_protocol::play;
        let Some(peer)=self.player_by_uuid(to).and_then(|id|self.peers.get(&id)) else{return;};
        match update{
            Title::Clear{reset}=>send(&peer.commands,play::clear_titles(*reset)),
            Title::Show{title,subtitle,times}=>{
                if let Some([start,stay,end])=*times{send(&peer.commands,play::set_titles_animation(start,stay,end));}
                if let Some(subtitle)=subtitle{send(&peer.commands,play::set_subtitle_text(&component(subtitle)));}
                if let Some(title)=title{send(&peer.commands,play::set_title_text(&component(title)));}
            }
        }
    }

    fn show_dialog(&self, to: u128, dialog: &Tag) {
        if let Some(peer) = self.player_by_uuid(to).and_then(|id| self.peers.get(&id)) {
            send(&peer.commands, calcite_protocol::play::show_inline_dialog(dialog));
        }
    }

    fn clear_dialog(&self, to: u128) {
        if let Some(peer) = self.player_by_uuid(to).and_then(|id| self.peers.get(&id)) {
            send(&peer.commands, calcite_protocol::play::clear_dialog());
        }
    }

    fn send_resource_pack(&mut self, player: u128, id: u128, url: &str, hash: &str,
                          required: bool, prompt: Option<&Message>) {
        self.push_pack(player, id, url, hash, required, prompt);
    }

    fn remove_resource_pack(&mut self, player: u128, id: Option<u128>) {
        self.pop_pack(player, id);
    }

    fn server_resource_pack(&self) -> Option<(u128, String, String, bool, Option<String>)> {
        let pack = self.shared.properties.server_pack.as_ref()?;
        let prompt = pack.prompt.as_ref().map(|tag| Message::from_tag(tag).serialize_legacy('§', true, true));
        Some((pack.id, pack.url.clone(), pack.hash.clone(), pack.required, prompt))
    }

    fn player_resource_pack_status(&self, player: u128) -> Option<(i32, Option<String>)> {
        self.player(self.player_by_uuid(player)?)?.resource_packs.status()
    }

    fn ping(&self, uuid: u128) -> i32 {
        self.player_by_uuid(uuid).and_then(|id| self.player(id)).map_or(0, |p| p.latency())
    }

    fn default_game_mode(&self) -> &'static str {
        super::commands::GAME_MODES[usize::from(self.shared.settings.default_game_mode)]
    }

    fn spawn_radius(&self)->i32{self.shared.properties.spawn_protection}
    fn set_spawn_radius(&mut self,radius:i32){self.shared.properties.set_spawn_protection(radius);}
    fn favicon(&self)->Option<String>{
        self.shared.favicon.as_deref().map(crate::favicon::data_url)
    }

    fn max_players(&self) -> i32 {
        self.shared.properties.max_players
    }

    fn settings(&self) -> calcite_plugins::ServerSettings<'_> {
        let props=&self.shared.properties;
        calcite_plugins::ServerSettings {
            host:&props.server_ip,
            port:props.server_port,
            motd:&props.motd,
            query_enabled:props.enable_query,
            query_port:props.query_port,
            view_distance:props.view_distance,
            simulation_distance:props.simulation_distance,
            allow_flight:props.allow_flight,
            enforce_secure_profile:props.enforce_secure_profile,
            hardcore:props.hardcore,
            allowlist:props.white_list,
            enforce_allowlist:props.enforce_whitelist,
            idle_timeout:props.player_idle_timeout,
            compression_threshold:props.network_compression_threshold,
            generate_structures:props.generate_structures,
        }
    }

    fn online_mode(&self) -> bool {
        self.shared.properties.online_mode
    }

    fn coordinates(&self,input:&str,kind:calcite_plugins::CoordinateKind,from:Option<Sender>)->Result<calcite_plugins::Coordinates,String>{
        use calcite_plugins::CoordinateKind;
        use super::commands::coordinates::{parse,CoordinateType};
        let mut reader=calcite_brigadier::StringReader::new(input);
        let format=match kind{
            CoordinateKind::Block=>CoordinateType::BlockPos,
            CoordinateKind::Fine=>CoordinateType::Vec3,
            CoordinateKind::Offset=>CoordinateType::Offset,
            CoordinateKind::Flat(center)=>CoordinateType::Vec2(center),
        };
        let coordinates=parse(&mut reader,format).map_err(|e|e.message.translation_key().unwrap_or("argument.pos.invalid").to_owned())?;
        let position=if let Some(sender)=from{
            let source=self.plugin_source(sender).ok_or("argument.entity.notfound.player")?;
            Some(if matches!(kind,CoordinateKind::Block){coordinates.block_pos(&source).map(f64::from)}else{coordinates.position(&source)})
        }else{None};
        Ok(calcite_plugins::Coordinates{consumed:reader.cursor(),relative:coordinates.relative_axes(),position})
    }

    fn select(&self,input:&str,single:bool,players_only:bool,from:Option<Sender>)->Result<calcite_plugins::Selection,String>{
        fn failure(error:super::commands::CommandError)->String{
            error.message.translation_key().unwrap_or("argument.entity.invalid").to_owned()
        }
        let mut reader=calcite_brigadier::StringReader::new(input);
        let selector=super::commands::parse_entity(&mut reader,true,single,players_only).map_err(failure)?;
        let mut selection=calcite_plugins::Selection{
            consumed:reader.cursor(),limit:selector.max_results,includes_entities:selector.includes_entities,
            current_entity:selector.current_entity,targets:Vec::new()
        };
        if let Some(from)=from{
            if !input[reader.cursor()..].trim().is_empty(){return Err("argument.entity.invalid".into());}
            let source=self.plugin_source(from).ok_or("argument.entity.notfound.player")?;
            let targets=if players_only{
                self.find_players(&selector,&source).map_err(failure)?.into_iter().map(super::commands::Target::Player).collect()
            }else{self.find_entities(&selector,&source).map_err(failure)?};
            selection.targets=targets.into_iter().filter_map(|target|self.view(target).map(|v|v.uuid())).collect();
        }
        Ok(selection)
    }

    fn dispatch(&mut self, from: Sender, command: &str) -> bool {
        let Some(source)=self.plugin_source(from) else{return false;};
        let command = super::commands::trim_slash(command);
        self.perform_command(source, command.strip_prefix("minecraft:").unwrap_or(command));
        true
    }
}
