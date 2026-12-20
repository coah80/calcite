pub(super) mod chat;
mod movement;
pub mod player_inventory;
pub mod world;
pub mod smp;
mod entity_use;
use entity_use::{ATTACK,MANIPULATE};
pub(super) use entity_use::{INTERACT,AT};
mod damage;
mod death;
use damage::{DAMAGE,BY_BLOCK,BY_ENTITY};
pub(super) const DEATH:&str="org/bukkit/event/entity/EntityDeathEvent";
pub(super) const PLAYER_DEATH:&str="org/bukkit/event/entity/PlayerDeathEvent";
mod respawn;
pub use respawn::Respawn;
mod departure;
mod velocity;
use departure::{Departure,KICK,QUIT_REASON};
pub use movement::Motion;
use movement::{SPRINT,FLIGHT,HELD,MOVE,TELEPORT,CHANGED};
pub use chat::{ChatInput,ChatOutput};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ristretto_classfile::attributes::AnnotationElement;

use super::{COMPONENT, MANAGER};

pub(super) const MOUNT:&str="org/bukkit/event/entity/EntityMountEvent";
pub(super) const DISMOUNT:&str="org/bukkit/event/entity/EntityDismountEvent";
pub(super) const HANDLERS:&str="org/bukkit/event/HandlerList";
pub(super) const REGISTERED:&str="org/bukkit/plugin/RegisteredListener";
pub(super) const RESULT:&str="org/bukkit/event/Event$Result";
pub(super) const SWIM:&str="org/bukkit/event/entity/EntityToggleSwimEvent";
pub(super) const SNEAK:&str="org/bukkit/event/player/PlayerToggleSneakEvent";
pub(super) const FOOD:&str="org/bukkit/event/entity/FoodLevelChangeEvent";
pub(super) const REGAIN:&str="org/bukkit/event/entity/EntityRegainHealthEvent";
use crate::java::arg;
use crate::vm::{Fault, Class, Data, Execution, Member, Result, Value, reference_type};
use crate::{Log, Message, Plugins, Sender, Server};

const HANDLER: &str = "Lorg/bukkit/event/EventHandler;";
pub(crate) fn has_event_handlers(class:&str)->bool{
    assignable(class,"org/bukkit/event/Event")&&!matches!(class,"org/bukkit/event/Event"|"org/bukkit/event/player/PlayerEvent"|"org/bukkit/event/entity/EntityEvent"|"org/bukkit/event/world/WorldEvent"|"org/bukkit/event/server/ServerEvent"|"org/bukkit/event/block/BlockEvent"|"org/bukkit/event/server/PluginEvent")
}

pub(super) const INITIAL_SPAWN:&str="io/papermc/paper/event/player/AsyncPlayerSpawnLocationEvent";
pub(super) const LEGACY_SPAWN:&str="org/spigotmc/event/player/PlayerSpawnLocationEvent";
pub(super) const CONFIGURATION:&str="io/papermc/paper/connection/PlayerConfigurationConnection";
pub(super) const CUSTOM_CLICK_EVENT:&str="io/papermc/paper/event/player/PlayerCustomClickEvent";
pub(super) const OPEN_SIGN:&str="io/papermc/paper/event/player/PlayerOpenSignEvent";
pub(super) const ADVANCEMENT_GRANT:&str="com/destroystokyo/paper/event/player/PlayerAdvancementCriterionGrantEvent";
pub(super) const PRE_CREATURE_SPAWN:&str="com/destroystokyo/paper/event/entity/PreCreatureSpawnEvent";
pub(super) const PLAYER_SET_SPAWN:&str="com/destroystokyo/paper/event/player/PlayerSetSpawnEvent";
pub(super) const PLAYER_SPAWN_CHANGE:&str="org/bukkit/event/player/PlayerSpawnChangeEvent";
pub(super) const ENTITY_PORTAL_READY:&str="io/papermc/paper/event/entity/EntityPortalReadyEvent";
const JOIN: &str = "org/bukkit/event/player/PlayerJoinEvent";
const QUIT: &str = "org/bukkit/event/player/PlayerQuitEvent";
const CHAT: &str = "org/bukkit/event/player/AsyncPlayerChatEvent";
pub(super) const PAPER_CHAT: &str = "io/papermc/paper/event/player/AsyncChatEvent";
const PLAYER_COMMAND: &str = "org/bukkit/event/player/PlayerCommandPreprocessEvent";
const SERVER_COMMAND: &str = "org/bukkit/event/server/ServerCommandEvent";
const REMOTE_COMMAND: &str = "org/bukkit/event/server/RemoteServerCommandEvent";
pub(super) const PRIORITIES: [&str; 6] = ["LOWEST", "LOW", "NORMAL", "HIGH", "HIGHEST", "MONITOR"];

#[derive(Default, PartialEq, Debug)]
pub enum Change<T> {
    #[default]
    Keep,
    Cancel,
    Replace(T),
}

#[derive(Clone)]
enum Handler {
    Velocity,
    Method(Arc<Class>, usize),
    Executor(Value),
}

#[derive(Clone)]
struct Listener {
    owner: usize,
    priority: i32,
    ignore_cancelled: bool,
    listener: Value,
    handler: Handler,
    registration:Value,
}

const WORLD_SAVE:&str="org/bukkit/event/world/WorldSaveEvent";
const CHUNK:&str="org/bukkit/event/world/ChunkEvent";
const CHUNK_LOAD:&str="org/bukkit/event/world/ChunkLoadEvent";
const CHUNK_UNLOAD:&str="org/bukkit/event/world/ChunkUnloadEvent";

#[derive(Default)]
pub(super) struct Events {
    handlers: HashMap<String, Vec<Listener>>,
    revision: u64,
    positions:HashMap<u128,crate::Location>,
    departures:HashMap<u128,Departure>,
    kicking:HashSet<u128>,
    saving:HashSet<usize>,
    unloading: HashSet<usize>,
    last_damage: HashMap<u128,Value>,
    velocity_view:Value,
    velocity_keys:Vec<(String,Value)>,
    velocity_seen:Vec<Value>,
    firing:Vec<Value>,
}

impl Events {
    fn add(&mut self, class: &str, listener: Listener) {
        let handlers = self.handlers.entry(class.into()).or_default();
        if handlers.is_empty() { self.revision += 1; }
        let index = handlers.partition_point(|h| h.priority <= listener.priority);
        handlers.insert(index, listener);
    }

    fn retain(&mut self, f: impl Fn(&Listener) -> bool) {
        let previous = self.handlers.len();
        self.handlers.retain(|_, handlers| {
            handlers.retain(&f);
            !handlers.is_empty()
        });
        if self.handlers.len() != previous { self.revision += 1; }
    }

    pub fn remove(&mut self, owner: usize) {
        self.retain(|entry| entry.owner != owner);
    }

    pub fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.last_damage.values().copied());
        roots.push(self.velocity_view);
        roots.extend(self.velocity_keys.iter().map(|entry|entry.1));
        roots.extend(self.velocity_seen.iter().chain(&self.firing).copied());
        for entry in self.handlers.values().flatten() {
            roots.extend([entry.listener,entry.registration]);
            if let Handler::Executor(executor) = entry.handler { roots.push(executor); }
        }
    }
}

pub(crate) fn base_event_field(m:Member<'_>)->Option<&'static str>{
    Some(match (m.name,m.descriptor){
        ("player","Lorg/bukkit/entity/Player;")=>"org/bukkit/event/player/PlayerEvent",
        ("entity","Lorg/bukkit/entity/Entity;")=>"org/bukkit/event/entity/EntityEvent",
        ("block","Lorg/bukkit/block/Block;")=>"org/bukkit/event/block/BlockEvent",
        ("world","Lorg/bukkit/World;")=>"org/bukkit/event/world/WorldEvent",
        ("plugin","Lorg/bukkit/plugin/Plugin;")=>"org/bukkit/event/server/PluginEvent",
        _=>return None,
    })
}

fn event_key(class:&str)->&str{
    match class{
        super::ping::BUKKIT=>super::ping::PAPER,
        smp::MULTI => super::block_events::PLACE,
        smp::CRAFT => smp::CLICK,
        BY_ENTITY|BY_BLOCK=>DAMAGE,
        PLAYER_DEATH=>DEATH,
        AT=>INTERACT,
        player_inventory::ARROW=>player_inventory::PLAYER_PICKUP,
        world::HANGING_REMOVER => world::HANGING_BREAK,
        world::LIVING_TARGET => world::TARGET,
        world::SPAWN => world::ENTITY_SPAWN,
        _=>class,
    }
}

fn priority(name: &str) -> i32 {
    PRIORITIES.iter().position(|&p| p.eq_ignore_ascii_case(name)).unwrap_or(2) as i32
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    if smp::inherits(name, target) { return true; }
    match target {
        "org/bukkit/event/Cancellable" if player_inventory::cancellable(name) => true,
        "org/bukkit/event/Cancellable" if name == player_inventory::BREAK => false,
        player_inventory::PLAYER_PICKUP => name == player_inventory::ARROW,
        "org/bukkit/event/hanging/HangingEvent" => matches!(name, world::HANGING_PLACE | world::HANGING_BREAK | world::HANGING_REMOVER),
        world::HANGING_BREAK => name == world::HANGING_REMOVER,
        world::TARGET => name == world::LIVING_TARGET,
        world::ENTITY_SPAWN => matches!(name, world::SPAWN | world::LAUNCH),
        world::PISTON => matches!(name, world::EXTEND | world::RETRACT),
        world::HIT => name == world::SPLASH,
        "org/bukkit/event/Event" if name == world::REGISTER => true,
        "org/bukkit/event/Cancellable" if world::cancellable(name) || name==movement::ENTITY_TELEPORT => true,
        respawn::BASE=>matches!(name,respawn::BEFORE|respawn::AFTER),
        MOVE=>name==TELEPORT,
        INTERACT=>matches!(name,AT|MANIPULATE),
        chat::BASE=>matches!(name,PAPER_CHAT|chat::SYNC),
        super::ping::BUKKIT=>name==super::ping::PAPER,
        "org/bukkit/event/Event"=>name==respawn::AFTER||name==super::ping::PAPER||name.ends_with("Event") && (name.starts_with("org/bukkit/event/")||name.starts_with("io/papermc/paper/event/")||matches!(name,ADVANCEMENT_GRANT|PRE_CREATURE_SPAWN|PLAYER_SET_SPAWN|LEGACY_SPAWN)),
        "org/bukkit/event/player/PlayerEvent" => (name.starts_with("org/bukkit/event/player/") && name!=super::login::PRE) || matches!(name,OPEN_SIGN|ATTACK|PAPER_CHAT|chat::SYNC|chat::BASE|respawn::BASE|respawn::AFTER|ADVANCEMENT_GRANT|PLAYER_SET_SPAWN|LEGACY_SPAWN),
        "org/bukkit/event/entity/EntityEvent" => name.starts_with("org/bukkit/event/entity/") || name==ENTITY_PORTAL_READY,
        DAMAGE=>matches!(name,BY_ENTITY|BY_BLOCK),
        DEATH=>name==PLAYER_DEATH,
        super::block_events::EXP=>name==super::block_events::BREAK,
        "org/bukkit/event/block/BlockEvent" => name.starts_with("org/bukkit/event/block/"),
        "org/bukkit/event/world/WorldEvent" =>name.starts_with("org/bukkit/event/world/"),
        CHUNK=>matches!(name,CHUNK_LOAD|CHUNK_UNLOAD|world::ENTITIES_LOAD),
        "org/bukkit/event/server/ServerEvent" => name==world::REGISTER||name==super::ping::PAPER||name.starts_with("org/bukkit/event/server/")||name==super::commands::tab::ASYNC,
        "org/bukkit/event/Cancellable" => matches!(name, super::signs::CHANGE|OPEN_SIGN|AT|MANIPULATE|INTERACT|ATTACK|BY_ENTITY|BY_BLOCK|DEATH|PLAYER_DEATH|KICK|TELEPORT|SPRINT|FLIGHT|HELD|super::ping::PAPER| super::commands::tab::ASYNC|super::commands::tab::COMPLETE| MOUNT | DISMOUNT | SNEAK | SWIM | FOOD | REGAIN | PLAYER_COMMAND | CHAT | PAPER_CHAT | chat::BASE | chat::SYNC | "org/bukkit/event/player/PlayerChatEvent" | SERVER_COMMAND | REMOTE_COMMAND | ADVANCEMENT_GRANT | PRE_CREATURE_SPAWN | PLAYER_SET_SPAWN | PLAYER_SPAWN_CHANGE | ENTITY_PORTAL_READY)
            || name.ends_with("GameModeChangeEvent") || name.ends_with("BreakEvent") || name.ends_with("PlaceEvent") || name.ends_with("MoveEvent")
            || name.ends_with("InteractEvent") || name.ends_with("DamageEvent"),
        SERVER_COMMAND => name == REMOTE_COMMAND,
        _ => false,
    }
}

impl Plugins {
    pub fn combat_hooks(&self)->crate::CombatHooks{
        crate::CombatHooks{attack:self.listens(ATTACK),interact:self.listens(INTERACT),damage:self.listens(DAMAGE),death:self.listens(DEATH)}
    }

    pub(super) fn forget_dead_entities(&mut self,server:&dyn Server){
        self.bindings.events.last_damage.retain(|&id,_|server.entity(id).is_some());
    }

    pub fn listener_revision(&self) -> u64 { self.bindings.events.revision }

    pub fn listens(&self, class: &str) -> bool {
        self.bindings.events.handlers.contains_key(event_key(class))
    }

    pub(crate) fn event<T: Default>(
        &mut self, server: &mut dyn Server, class: &str,
        callback: impl FnOnce(&mut Execution<'_>, Value) -> Result<T>,
    ) -> T {
        let Some(handler) = self.bindings.events.handlers.get(event_key(class)).and_then(|handlers| handlers.first()) else {
            return T::default();
        };
        self.attempt(Some(server), handler.owner, class, |exec| {
            let event = exec.allocate(class, Data::Empty)?;
            callback(exec, event)
        }).unwrap_or_default()
    }

    pub fn initial_spawn(&mut self,server:&mut dyn Server,login:&crate::Login<'_>,new_player:bool)->Option<crate::Location>{
        let spawn=self.event(server,INITIAL_SPAWN,|exec,event|{
            let destination=exec.location_object(login.spawn.ok_or_else(crate::vm::Fault::null)?,None)?;
            let connection=exec.new_object(CONFIGURATION)?;
            let id=exec.uuid(login.id)?;
            let name=exec.string(login.name)?;
            let profile=exec.new_profile(id,name)?;
            exec.put(connection,"profile",profile)?;
            let address=exec.socket_address(login.address)?;
            exec.put(connection,"address",address)?;
            exec.put(event,"connection",connection)?;
            exec.put(event,"spawn",destination)?;
            exec.put(event,"new",new_player.into())?;
            exec.put(event,"async",true.into())?;
            exec.background=true;
            exec.fire(event)?;
            exec.event_location(exec.field(event,"spawn")).map(Some)
        });
        let start=spawn.or(login.spawn)?;
        self.event(server,LEGACY_SPAWN,|exec,event|{
            let player=exec.sender(Sender::Player(login.id))?;
            let name=exec.string(login.name)?;
            let session=exec.location_object(start,None)?;
            let destination=exec.location_object(start,None)?;
            exec.put(player,"sessionName",name)?;
            exec.put(player,"sessionLocation",session)?;
            exec.put(event,"player",player)?;
            exec.put(event,"spawn",destination)?;
            exec.background=false;
            exec.fire(event)?;
            exec.put(player,"sessionName",Value::Null)?;
            exec.event_location(exec.field(event,"spawn")).map(Some)
        }).or(spawn)
    }

    pub fn cancel_sign_editor(&mut self,server:&mut dyn Server,id:u128,level:usize,pos:[i32;3],front:bool,placed:bool)->bool{
        self.event(server,OPEN_SIGN,|exec,event|{
            exec.set_block_event(event,id,level,pos)?;
            let sign=exec.snapshot(exec.field(event,"block"),super::worlds::SNAPSHOT)?;
            let side=exec.enum_value("org/bukkit/block/sign/Side",if front{"FRONT"}else{"BACK"})?;
            let cause=exec.enum_value("io/papermc/paper/event/player/PlayerOpenSignEvent$Cause",if placed{"PLACE"}else{"INTERACT"})?;
            exec.put(event,"sign",sign)?;
            exec.put(event,"side",side)?;
            exec.put(event,"cause",cause)?;
            exec.fire(event)?;
            Ok(exec.cancelled(event))
        })
    }

    pub fn cancel_sneak(&mut self,server:&mut dyn Server,id:u128,sneaking:bool)->bool{
        self.event(server,SNEAK,|exec,event|exec.cancel_toggle(event,id,sneaking))
    }

    pub fn cancel_swim(&mut self,server:&mut dyn Server,id:u128,swimming:bool)->bool{
        self.event(server,SWIM,|exec,event|exec.cancel_toggle(event,id,swimming))
    }

    pub fn cancel_ride(&mut self,server:&mut dyn Server,id:u128,vehicle:u128,mount:bool,cancellable:bool)->bool{
        self.event(server,if mount{MOUNT}else{DISMOUNT},|exec,event|{
            let rider=exec.entity_value(id)?;
            let vehicle=exec.entity_value(vehicle)?;
            exec.put(event,"entity",rider)?;
            exec.put(event,"vehicle",vehicle)?;
            exec.put(event,"cancellable",cancellable.into())?;
            Ok((!exec.fire_checked(event)?||exec.cancelled(event))&&cancellable)
        })
    }

    pub fn player_notice(&mut self, server: &mut dyn Server, id: u128, join: bool, message: &str) -> Change<Message> {
        self.proxy_notice(server,id,join);
        let kind = if join { JOIN } else { QUIT };
        let departure=if join{None}else{self.bindings.events.departures.remove(&id)};
        let result = self.message_event(server, kind, Sender::Player(id), message,departure.as_ref());
        let result=if result==Change::Keep{departure.map(|leave|leave.message).unwrap_or_default()}else{result};
        if join {
            self.announce_channels(server, id);
        } else {
            self.disconnect_player(server,id);
        }
        result
    }

    pub(super) fn disconnect_player(&mut self,server:&mut dyn Server,id:u128){
        self.inventory_closed(server,id,"DISCONNECT");
        self.bindings.events.positions.remove(&id);
        self.bindings.events.last_damage.remove(&id);
        self.bindings.permissions.disconnect(id);
        self.bindings.bars.disconnect(id);
        self.bindings.pack_callbacks.retain(|&(player, _), _| player != id);
        self.bindings.messaging.disconnect(id);
        self.bindings.channels.disconnect(id);
        if let Some(&player)=self.bindings.senders.get(&id){
            if let Ok(object)=self.heap.object(player){
                let owner=object.owner;
                self.attempt(Some(server),owner,"player disconnect",|exec|exec.save_disconnected_player(player,id));
            }
            self.retire(server,player);
        }
        self.bindings.senders.remove(&id);
        self.bindings.command_updates.remove(&id);
        self.bindings.hidden_commands.remove(&id);
    }

    pub(super) fn command_event(&mut self, server: &mut dyn Server, from: Sender, line: &str) -> Change<String> {
        let kind = match from {
            Sender::Player(_) => PLAYER_COMMAND,
            Sender::Console => SERVER_COMMAND,
            Sender::Remote => REMOTE_COMMAND,
        };
        if !self.listens(kind) { return Change::Keep; }
        let input = if kind == PLAYER_COMMAND { format!("/{line}") } else { line.into() };
        match self.message_event(server, kind, from, &input,None) {
            Change::Replace(message) if kind == PLAYER_COMMAND =>
                message.text().strip_prefix('/').map_or(Change::Cancel, |s| Change::Replace(s.into())),
            Change::Replace(message) => Change::Replace(message.text().into()),
            Change::Keep => Change::Keep,
            Change::Cancel => Change::Cancel,
        }
    }

    fn message_event(
        &mut self, server: &mut dyn Server, class: &str, from: Sender, message: &str,departure:Option<&Departure>,
    ) -> Change<Message> {
        self.event(server, class, |exec, event| {
            let sender = exec.sender(from)?;
            exec.put(event, "player", sender)?;
            if class==QUIT{
                let reason=exec.enum_value(QUIT_REASON,departure.map_or("DISCONNECTED",|d|d.reason))?;
                exec.put(event,"quitReason",reason)?;
            }
            let original=match departure.map(|notice|&notice.message){
                Some(Change::Cancel)=>Value::Null,
                Some(Change::Replace(text))=>exec.component(text.clone())?,
                _=>exec.string(message)?,
            };
            exec.put(event, "message", original)?;
            exec.put(event, "original", original)?;
            exec.fire(event)?;
            let output = exec.field(event, "message");
            if exec.cancelled(event) || output == Value::Null {
                return Ok(Change::Cancel);
            }
            if output==original{return Ok(Change::Keep);}
            Ok(Change::Replace(exec.message(output)?))
        })
    }

    pub fn before_world_save(&mut self,server:&mut dyn Server,index:usize){
        if self.bindings.events.saving.insert(index){
            self.world_event(server,index,WORLD_SAVE);
            self.bindings.events.saving.remove(&index);
        }
    }

    pub(crate) fn world_event(&mut self,server:&mut dyn Server,index:usize,class:&str) {
        self.event(server,class,|exec,event|{
            let world=exec.world_value(index)?;
            exec.put(event,"world",world)?;
            exec.fire(event)
        });
    }

    pub(crate) fn plugin_event(&mut self, server: &mut dyn Server, plugin: usize, class: &str) {
        self.event(server, class, |exec, event| {
            exec.put(event, "plugin", exec.vm.plugins[plugin].instance)?;
            exec.fire(event)
        });
    }

    pub fn server_load(&mut self, server: &mut dyn Server, reload: bool) {
        if reload{
            for owner in self.activation_order.clone(){
                self.attempt(Some(server),owner,"command reload",|exec|exec.reload_registrar(owner));
            }
            self.sponge_refresh(server);
        }
        self.event(server, "org/bukkit/event/server/ServerLoadEvent", |exec, event| {
            let class = "org/bukkit/event/server/ServerLoadEvent$LoadType";
            let kind = exec.named(class, if reload { "RELOAD" } else { "STARTUP" })?;
            exec.put(event, "type", kind)?;
            exec.fire(event)
        });
    }
}

impl Execution<'_> {
    pub(crate) fn register_listener(&mut self, listener: Value, owner: usize) -> Result<()> {
        let object = self.vm.heap.object(listener)?;
        let mut source = self.vm.classes.find(object.owner, &object.class)?;
        let mut seen = HashSet::new();
        let mut overrides = HashSet::new();
        while let Some(class) = source {
            if !seen.insert(class.slot) { break; }
            for (index, method) in class.file.methods.iter().enumerate() {
                let signature = class.signature(method)?;
                if !overrides.insert((signature.name.to_owned(), signature.descriptor.to_owned())) { continue; }
                for annotation in class.annotations(&method.attributes) {
                    let kind = class.utf8(annotation.type_index)?;
                    if !matches!(kind, HANDLER | "Lnet/md_5/bungee/event/EventHandler;"
                        | "Lcom/velocitypowered/api/event/Subscribe;") { continue; }
                    let mut args = signature.arguments();
                    let Some(event) = args.next().and_then(reference_type) else { continue };
                    if let Some(extra)=args.next()&&!(kind=="Lcom/velocitypowered/api/event/Subscribe;"&&extra=="Lcom/velocitypowered/api/event/Continuation;"&&args.next().is_none()){continue;}
                    let mut ignore_cancelled = false;
                    let velocity=kind=="Lcom/velocitypowered/api/event/Subscribe;";
                    let mut order=if kind==HANDLER{priority("NORMAL")}else{0};
                    for pair in &annotation.elements {
                        match (class.utf8(pair.name_index)?, &pair.value) {
                            ("priority" | "order", AnnotationElement::Enum { const_name_index, .. }) =>
                                order=if velocity{
                                    match class.utf8(*const_name_index)?{"FIRST"=>-32768,"EARLY"=>-16384,"LATE"=>16384,"LAST"=>32767,_=>0}
                                }else{priority(class.utf8(*const_name_index)?)},
                            ("ignoreCancelled", AnnotationElement::Boolean { const_value_index }) =>
                                ignore_cancelled = self.constant(&class, *const_value_index)?.truth(),
                            ("priority", AnnotationElement::Byte { const_value_index }
                                | AnnotationElement::Short { const_value_index }) =>
                                order = self.constant(&class, *const_value_index)?.int()?.saturating_mul(if velocity{-1}else{1}),
                            _ => {}
                        }
                    }
                    let registration=self.registration_object(owner)?;
                    self.register_event_handler(event,Listener{owner, priority:order, ignore_cancelled,listener,
                        handler:Handler::Method(Arc::clone(&class),index),registration})?;
                }
            }
            source = match &class.parent {
                Some(parent) => self.vm.classes.find(class.owner, parent)?,
                None => None,
            };
        }
        Ok(())
    }

    fn registration(&self,registration:Value)->Listener{
        Listener{
            registration,
            owner:self.module(self.field(registration,"plugin")),
            listener:self.field(registration,"listener"),
            priority:self.field(self.field(registration,"priority"),"ordinal").int().unwrap_or(2),
            ignore_cancelled:self.field(registration,"ignoreCancelled").truth(),
            handler:Handler::Executor(self.field(registration,"executor")),
        }
    }

    fn handler_type(&mut self,owner:usize,event:&str)->Result<String>{
        let mut name=event.to_owned();
        let mut loader=owner;
        for _ in 0..128{
            if has_event_handlers(&name)||!self.vm.classes.is_a(loader,&name,"org/bukkit/event/Event")?{break;}
            let Some(class)=self.vm.classes.find(loader,&name)?else{break};
            if class.method("getHandlerList","()Lorg/bukkit/event/HandlerList;").is_some(){break;}
            let Some(parent)=class.parent.as_ref()else{break};
            if parent=="org/bukkit/event/Event"{break;}
            name=parent.clone();
            loader=class.owner;
        }
        Ok(event_key(&name).into())
    }

    pub(super) fn register_velocity_handler(&mut self,ty:Value,listener:Value,priority:i32)->Result<()>{
        let event=self.text(ty)?.to_owned();
        let registration=self.registration_object(self.owner)?;
        self.register_event_handler(&event,Listener{owner:self.owner,priority,ignore_cancelled:false,listener,handler:Handler::Velocity,registration})
    }

    fn register_event_handler(&mut self,event:&str,handler:Listener)->Result<()>{
        let registration=handler.registration;
        let group=self.handler_type(handler.owner,event)?;
        if group!=event&&event!=super::ping::BUKKIT{
            let ty=self.string(event)?;
            self.put(registration,"eventType",ty)?;
        }
        self.put(registration,"listener",handler.listener)?;
        self.put(registration,"plugin",self.vm.plugins[handler.owner].instance)?;
        self.put(registration,"ignoreCancelled",handler.ignore_cancelled.into())?;
        let priority=self.enum_at("org/bukkit/event/EventPriority",handler.priority.clamp(0,5))?;
        self.put(registration,"priority",priority)?;
        if let Handler::Executor(executor)=handler.handler{
            self.put(registration,"executor",executor)?;
        }
        self.vm.bindings.events.add(&group,handler);
        Ok(())
    }

    fn run_listener(&mut self,entry:&Listener,event:Value)->Result<Value>{
        if let Ok(ty)=self.text(self.field(entry.registration,"eventType")){
            let ty=ty.to_owned();
            if !self.is_instance(event,&ty)?{return Ok(Value::Null);}
        }
        if entry.ignore_cancelled&&self.current_cancellation(event)?{return Ok(Value::Null);}
        self.as_plugin(entry.owner,|exec|match &entry.handler{
            Handler::Velocity=>exec.virtual_call(entry.listener,"execute","(Ljava/lang/Object;)V",&[event]),
            Handler::Method(ty,index)=>{
                if ty.signature(&ty.file.methods[*index])?.arguments().count()==2{
                    let continuation=exec.velocity_continuation()?;
                    exec.execute(ty,*index,entry.listener,&[event,continuation])?;
                    if !exec.field(continuation,"resumed").truth()&&!exec.field(exec.field(continuation,"future"),"done").truth(){
                        return Err(Fault::invalid("event continuation did not resume"));
                    }
                    return Ok(Value::Null);
                }
                let task=exec.execute(ty,*index,entry.listener,&[event])?;
                if exec.vm.heap.class(task).ok()!=Some(super::proxy::EVENT_TASK){return Ok(task);}
                let old=std::mem::replace(&mut exec.background,true);
                let result=exec.virtual_call(exec.field(task,"runnable"),"run","()V",&[]);
                exec.background=old;
                result
            }
            Handler::Executor(executor)=>exec.virtual_call(*executor,"execute",
                "(Lorg/bukkit/event/Listener;Lorg/bukkit/event/Event;)V",&[entry.listener,event]),
        })
    }

    pub(super) fn cancel_toggle(&mut self,event:Value,id:u128,state:bool)->Result<bool>{
        let player=self.sender(Sender::Player(id))?;
        self.put(event,if self.vm.heap.class(event)?==SWIM{"entity"}else{"player"},player)?;
        self.put(event,"state",state.into())?;
        Ok(!self.fire_checked(event)?||self.cancelled(event))
    }

    pub(crate) fn cancelled(&self, event: Value) -> bool {
        self.field(event, "cancelled").truth()
    }

    fn current_cancellation(&mut self,event:Value)->Result<bool>{
        if self.is_instance(event,"org/bukkit/event/Cancellable")?{
            return self.virtual_call(event,"isCancelled","()Z",&[]).map(Value::truth);
        }
        Ok(false)
    }

    pub(super) fn fire_plugin_listeners(&mut self,event:Value)->Result<()>{
        let class=self.vm.heap.class(event)?;
        let handlers=self.vm.bindings.events.handlers.get(class).cloned().unwrap_or_default();
        for entry in handlers{
            if entry.owner==self.owner{self.run_listener(&entry,event)?;}
        }
        Ok(())
    }

    pub(super) fn unregister_listeners(&mut self,owner:usize,listener:Option<Value>){
        self.vm.bindings.events.retain(|entry|entry.owner!=owner||listener.is_some_and(|value|value!=entry.listener));
    }

    pub(crate) fn fire(&mut self,event:Value)->Result<()>{
        self.fire_checked(event).map(|_|())
    }

    pub(super) fn fire_checked(&mut self, event: Value) -> Result<bool> {
        self.dispatch_listeners(event, false)
    }

    pub(super) fn dispatch_listeners(&mut self, event: Value, completion: bool) -> Result<bool> {
        let start=self.event_failures;
        let class = Arc::clone(&self.object(event)?.class);
        let group=if has_event_handlers(&class)||self.vm.bindings.events.handlers.contains_key(event_key(&class)){
            std::borrow::Cow::Borrowed(event_key(&class))
        }else{
            std::borrow::Cow::Owned(self.handler_type(self.object(event)?.owner,&class)?)
        };
        let Some(mut handlers) = self.vm.bindings.events.handlers.get(group.as_ref()).cloned() else {
            return Ok(true);
        };
        self.velocity_filter(group.as_ref(),&mut handlers)?;
        self.vm.bindings.events.firing.push(Value::Null);
        let result=self.run_handlers(&handlers,event,completion);
        self.vm.bindings.events.firing.pop();
        result?;
        Ok(self.event_failures==start)
    }

    fn run_handlers(&mut self,handlers:&[Listener],event:Value,completion:bool)->Result<()>{
        let class=Arc::clone(&self.object(event)?.class);
        for entry in handlers {
            if !self.vm.plugins[entry.owner].enabled{continue;}
            let run = |exec: &mut Self| exec.run_listener(entry, event);
            let result = if completion { self.completion_handler(run) } else { run(self) };
            if let Err(error)=result{
                self.event_failures+=1;
                self.as_plugin(entry.owner,|exec|exec.log(Log::Error,&format!("{class} handler failed: {error}")));
            }
            let future=self.vm.bindings.events.firing.last().copied().unwrap_or(Value::Null);
            if future!=Value::Null&&self.field(future,"done").truth(){break;}
        }
        Ok(())
    }

    pub(super) fn event_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        if let Some(value) = self.player_inventory_api(m, this, args)? {
            return Ok(Some(value));
        }
        if smp::native(m.class) && let Some(value) = self.smp_event_api(m, this, args)? { return Ok(Some(value)); }
        if world::cancellable(m.class) && let Some(value) = self.world_event_api(m, this, args)? {
            return Ok(Some(value));
        }
        if matches!(m.class,ATTACK|AT|INTERACT|MANIPULATE)&&let Some(value)=self.entity_interaction_api(m,this,args)?{
            return Ok(Some(value));
        }
        if matches!(m.class,DEATH|PLAYER_DEATH)&&let Some(value)=self.death_event_api(m,this,args)?{
            return Ok(Some(value));
        }
        if matches!(m.class,DAMAGE|BY_ENTITY|BY_BLOCK)&&let Some(value)=self.damage_event_api(m,this,args)?{
            return Ok(Some(value));
        }
        if matches!(m.class,respawn::BASE|respawn::BEFORE|respawn::AFTER)&&let Some(value)=self.respawn_api(m,this,args)?{
            return Ok(Some(value));
        }
        if matches!(m.class,KICK|QUIT)&&let Some(value)=self.departure_api(m,this,args)?{
            return Ok(Some(value));
        }
        if matches!(m.class,MOVE|TELEPORT|HELD|CHANGED|movement::ENTITY_TELEPORT)&&let Some(value)=self.move_event_api(m,this,args)?{
            return Ok(Some(value));
        }
        if (m.class==super::interact::EVENT||self.vm.heap.class(this).ok()==Some(super::interact::EVENT))&&let Some(value)=self.interact_api(m,this,args)?{
            return Ok(Some(value));
        }
        if m.class.starts_with("org/bukkit/event/block/") && let Some(value)=self.block_event_api(m,this,args)?{
            return Ok(Some(value));
        }
        let result = match (m.class, m.name) {
            (MANAGER, "registerEvents") => {
                self.register_listener(first()?, self.module(arg(args, 1)?))?;
                Null
            }
            (MANAGER, "registerEvent") => {
                let event = self.text(first()?)?.to_owned();
                let listener = arg(args, 1)?;
                let priority = priority(self.text(arg(args, 2)?)?);
                let handler = Handler::Executor(arg(args, 3)?);
                let owner = self.module(arg(args, 4)?);
                let ignore_cancelled = args.get(5).is_some_and(|v| v.truth());
                let registration=self.new_object(REGISTERED)?;
                self.register_event_handler(&event, Listener { owner, handler, ignore_cancelled, priority, listener,registration })?;
                Null
            }
            ("org/bukkit/event/EventHandler","ignoreCancelled")=>false.into(),
            ("org/bukkit/event/EventHandler","priority")=>self.enum_at("org/bukkit/event/EventPriority",priority("NORMAL"))?,
            (REGISTERED,"<init>")=>{
                for (i,key) in ["listener","executor","priority","plugin","ignoreCancelled"].into_iter().enumerate(){
                    self.put(this,key,arg(args,i)?)?;
                }
                Null
            }
            (REGISTERED,"getListener")=>self.field(this,"listener"),
            (REGISTERED,"getPlugin")=>self.field(this,"plugin"),
            (REGISTERED,"getPriority")=>self.field(this,"priority"),
            (REGISTERED,"isIgnoringCancelled")=>self.field(this,"ignoreCancelled"),
            (REGISTERED,"callEvent")=>{
                let event=first()?;
                let found=self.vm.bindings.events.handlers.values().flatten().find(|v|v.registration==this).cloned();
                let listener=found.unwrap_or_else(||self.registration(this));
                self.run_listener(&listener,event)?;
                Null
            }
            (HANDLERS,"bake"|"bakeAll")=>Null,
            (HANDLERS,"register"|"registerAll")=>{
                let class=self.text(this)?.to_owned();
                let registrations=if m.name=="register"{vec![first()?]}else{self.iterable_items(first()?)?};
                for registration in registrations{
                    let listener=self.registration(registration);
                    if self.vm.bindings.events.handlers.get(&class).is_some_and(|v|v.iter().any(|h|h.registration==registration)){
                        return Err(Fault::new("java/lang/IllegalStateException","listener is already registered"));
                    }
                    self.register_event_handler(&class,listener)?;
                }
                Null
            }
            (HANDLERS,"getHandlerLists")=>{
                let mut groups=self.vm.bindings.events.handlers.keys().cloned().collect::<Vec<_>>();
                groups.sort();
                let lists=groups.iter().map(|name|self.named(HANDLERS,name)).collect::<Result<_>>()?;
                self.list(lists)?
            }
            (HANDLERS,"getRegisteredListeners")=>{
                if this==Null{
                    let owner=self.module(first()?);
                    let values=self.vm.bindings.events.handlers.values().flatten().filter(|h|h.owner==owner).map(|h|h.registration).collect();
                    self.list(values)?
                }else{
                    let class=self.text(this)?;
                    let values=self.vm.bindings.events.handlers.get(class).into_iter().flatten().map(|h|h.registration).collect();
                    self.allocate(m.result(),Data::Values(values))?
                }
            }
            (MANAGER, "callEvent") => {
                self.fire(first()?)?;
                Null
            }
            (ty, "getHandlerList" | "getHandlers") if ty.ends_with("Event") => {
                let class = if this == Null { ty } else { self.vm.heap.class(this)? }.to_owned();
                let owner=if this==Null{self.owner}else{self.object(this)?.owner};
                let group=self.handler_type(owner,&class)?;
                self.named(HANDLERS,&group)?
            }
            (HANDLERS,"<init>")=>{
                let name=self.frames.last().map(|(class,_)|class.name.to_string()).unwrap_or_default();
                self.object_mut(this)?.data=Data::Text(name);
                Null
            }
            (HANDLERS, "unregister") => {
                let class = self.text(this)?.to_owned();
                let value = first()?;
                let owner = self.is_plugin(value).then(|| self.module(value));
                if let Some(entries) = self.vm.bindings.events.handlers.get_mut(&class) {
                    entries.retain(|h| h.listener != value && h.registration!=value && Some(h.owner) != owner);
                    if entries.is_empty() {
                        self.vm.bindings.events.handlers.remove(&class);
                        self.vm.bindings.events.revision += 1;
                    }
                }
                Null
            }
            (HANDLERS, "unregisterAll") => {
                if let Some(&v) = args.first() {
                    if self.is_plugin(v) {
                        self.vm.bindings.events.remove(self.module(v));
                    } else {
                        self.vm.bindings.events.retain(|h| h.listener != v);
                    }
                } else {
                    self.vm.bindings.events.handlers.clear();
                    self.vm.bindings.events.revision += 1;
                }
                Null
            }
            ("org/bukkit/event/player/PlayerEvent"|"org/bukkit/event/entity/EntityEvent"|"org/bukkit/event/block/BlockEvent"|"org/bukkit/event/world/WorldEvent"|"org/bukkit/event/server/PluginEvent","<init>")=>{
                let property=match m.class{
                    "org/bukkit/event/player/PlayerEvent"=>"player",
                    "org/bukkit/event/entity/EntityEvent"=>"entity",
                    "org/bukkit/event/block/BlockEvent"=>"block",
                    "org/bukkit/event/world/WorldEvent"=>"world",
                    _=>"plugin"
                };
                self.put(this,property,first()?)?;
                self.put(this,"async",args.get(1).copied().unwrap_or_default())?;
                Null
            }
            (MOUNT|DISMOUNT,"<init>")=>{
                self.put(this,"entity",first()?)?;
                self.put(this,"vehicle",arg(args,1)?)?;
                self.put(this,"cancellable",args.get(2).copied().unwrap_or(true.into()))?;
                Null
            }
            (MOUNT,"getMount")|(DISMOUNT,"getDismounted")=>self.field(this,"vehicle"),
            (DISMOUNT,"isCancellable")=>self.field(this,"cancellable"),
            (DISMOUNT,"setCancelled") if !self.field(this,"cancellable").truth()=>Null,
            (SNEAK|SWIM|SPRINT|FLIGHT,"<init>")=>{
                self.put(this,if m.class==SWIM{"entity"}else{"player"},first()?)?;
                self.put(this,"state",arg(args,1)?)?;
                Null
            }
            (SNEAK,"isSneaking")|(SWIM,"isSwimming")|(SPRINT,"isSprinting")|(FLIGHT,"isFlying")=>self.field(this,"state"),
            (FOOD,"<init>")=>{
                self.put(this,"entity",first()?)?;
                self.put(this,"food",arg(args,1)?)?;
                self.put(this,"item",args.get(2).copied().unwrap_or_default())?;
                Null
            }
            (FOOD,"getItem")=>{
                let item=self.field(this,"item");
                if item==Null{Null}else{self.virtual_call(item,"clone","()Lorg/bukkit/inventory/ItemStack;",&[])?}
            }
            (FOOD,"getFoodLevel")=>self.field(this,"food"),
            (FOOD,"setFoodLevel")=>{self.put(this,"food",first()?)?;Null}
            (REGAIN,"<init>")=>{
                self.put(this,"entity",first()?)?;
                self.put(this,"amount",arg(args,1)?)?;
                self.put(this,"reason",arg(args,2)?)?;
                self.put(this,"fast",args.get(3).copied().unwrap_or(false.into()))?;
                Null
            }
            (REGAIN,"getAmount")=>self.field(this,"amount"),
            (REGAIN,"getRegainReason")=>self.field(this,"reason"),
            (REGAIN,"isFastRegen")=>self.field(this,"fast"),
            (REGAIN,"setAmount")=>{self.put(this,"amount",first()?)?;Null}
            (CHUNK|CHUNK_LOAD|CHUNK_UNLOAD,"<init>")=>{
                let chunk=first()?;
                let world=self.virtual_call(chunk,"getWorld","()Lorg/bukkit/World;",&[])?;
                self.put(this,"chunk",chunk)?;
                self.put(this,"world",world)?;
                match m.class{
                    CHUNK_LOAD=>self.put(this,"newChunk",arg(args,1)?)?,
                    CHUNK_UNLOAD=>self.put(this,"saveChunk",args.get(1).copied().unwrap_or(true.into()))?,
                    _=>(),
                }
                Null
            }
            (world::ENTITIES_LOAD,"getEntities")=>self.field(this,"entities"),
            (CHUNK|CHUNK_LOAD|CHUNK_UNLOAD|world::ENTITIES_LOAD,"getChunk")=>self.field(this,"chunk"),
            (CHUNK_LOAD,"isNewChunk")=>self.field(this,"newChunk"),
            (CHUNK_UNLOAD,"isSaveChunk")=>self.field(this,"saveChunk"),
            (CHUNK_UNLOAD,"setSaveChunk")=>{self.put(this,"saveChunk",first()?)?;Null}
            ("org/bukkit/event/Event", "<init>") => {
                self.put(this, "async", args.first().copied().unwrap_or_default())?;
                Null
            }
            (_, name) if this != Null && (m.class.starts_with("org/bukkit/event/")
                || self.vm.heap.class(this)?.ends_with("Event")) => match name {
                "getEntity"=>self.field(this,"entity"),
                "getEntityType" if self.field(this,"entity")!=Null=>
                    self.virtual_call(self.field(this,"entity"),"getType","()Lorg/bukkit/entity/EntityType;",&[])?,
                "getConnection" if m.class==INITIAL_SPAWN=>self.field(this,"connection"),
                "isNewPlayer" if m.class==INITIAL_SPAWN=>self.field(this,"new"),
                "getSpawnLocation" if matches!(m.class,INITIAL_SPAWN|LEGACY_SPAWN)=>{
                    let location=self.event_location(self.field(this,"spawn"))?;
                    self.location_object(location,None)?
                }
                "setSpawnLocation" if matches!(m.class,INITIAL_SPAWN|LEGACY_SPAWN)=>{
                    let location=self.event_location(first()?)?;
                    let value=self.location_object(location,None)?;
                    self.put(this,"spawn",value)?;
                    Null
                }
                "getSign" if m.class==OPEN_SIGN=>self.field(this,"sign"),
                "getSide" if m.class==OPEN_SIGN=>self.field(this,"side"),
                "getCause" if m.class==OPEN_SIGN=>self.field(this,"cause"),
                "getBlock"=>self.field(this,"block"),
                "getWorld"=>self.field(this,"world"),
                "getPlayer" | "getSender" => self.field(this, "player"),
                "getPlugin" => self.field(this, "plugin"),
                "getProvider" => self.field(this, "provider"),
                "getCommands" if self.object(this)?.get("commands").is_some()=>self.field(this,"commands"),
                "getChannel" => self.field(this, "channel"),
                "getType" if self.object(this)?.get("type").is_some() => self.field(this, "type"),
                "isCancelled" => self.cancelled(this).into(),
                "setCancelled" => {
                    self.put(this, "cancelled", first()?)?;
                    Null
                }
                "getEventName" => {
                    let name = self.vm.heap.class(this)?.rsplit('/').next().unwrap_or_default().to_owned();
                    self.string(name)?
                }
                "isAsynchronous" => self.field(this, "async").truth().into(),
                "callEvent" => {
                    self.fire(this)?;
                    (!self.current_cancellation(this)?).into()
                }
                "getJoinMessage" | "getQuitMessage" | "getMessage" | "getCommand" | "getDeathMessage" => {
                    let v = self.field(this, "message");
                    if v == Null { Null } else { self.string(self.text(v)?.to_owned())? }
                }
                "setJoinMessage" | "setQuitMessage" | "setMessage" | "setCommand" | "setDeathMessage" => {
                    self.put(this, "message", first()?)?;
                    Null
                }
                "joinMessage" | "quitMessage" | "message" | "originalMessage" | "deathMessage" => {
                    if args.is_empty() {
                        let v = self.field(this, if name == "originalMessage" { "original" } else { "message" });
                        if v == Null || self.vm.heap.class(v)? != "java/lang/String" { v }
                        else { self.allocate(COMPONENT, Data::Text(self.text(v)?.into()))? }
                    } else {
                        self.put(this, "message", first()?)?;
                        Null
                    }
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

impl Execution<'_>{
    pub(super) fn request_world_save(&mut self,index:usize,world:Value)->Result<()>{
        if !self.vm.bindings.events.saving.insert(index){return Ok(());}
        let result=(||{
            if self.vm.bindings.events.handlers.contains_key(WORLD_SAVE){
                let event=self.new_object(WORLD_SAVE)?;
                self.put(event,"world",world)?;
                self.fire(event)?;
            }
            self.server_mut()?.save_world(index);
            Ok(())
        })();
        self.vm.bindings.events.saving.remove(&index);
        result
    }
}
