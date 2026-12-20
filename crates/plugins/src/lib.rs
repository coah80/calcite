mod api;
pub use api::world_events;
pub use api::player_inventory;
pub use api::smp_events;
mod combat;
pub use combat::{Health,HealthChange,Combat,CombatHooks,Damage,DamageModifier,DamageOrigin,HitStyle,Death,PlayerDeath,RespawnState};
mod archive;
mod items;
mod players;
mod attributes;
pub use attributes::{Attribute, AttributeModifier, AttributeUpdate, Attributes};
mod channel;
pub use channel::{LoginAction, PacketChannel};
mod packets;
mod entity_data;
pub use entity_data::{ArrowSetting, EntityData, EntityEdit, EntitySetting};
mod gameplay;
pub use gameplay::{Blast, BorderChange, BreakOptions, CooldownGroup, Gameplay, PlayerBorder};
pub mod scoreboard;
pub mod bossbars;
pub use packets::{EntityPacket, PositionMoveRotation, MetadataValue, MetadataField, ProfileEntry};
mod java;
mod lifecycle;
mod manifest;
mod sponge;
mod message;
mod vm;
mod world;

use std::collections::HashMap;
use std::path::PathBuf;

use api::Bindings;
use manifest::Manifest;
use vm::{Classes, Heap, Value};

pub use api::{Respawn,Motion,ChatInput,ChatOutput,PingQuery,PingReply,SampleEntry,BlockHit,Interact,Interaction,Use,InventoryClick,InventoryInput,MenuAction,Login,BlockDrops,BlockHooks,Change,Placement};
pub use players::{ClientOptions,PotionEffect,PlayerState,PlayerTime,PlayerUpdate,Players};
pub use calcite_physics::{Aabb,BlockHitResult,ClipBlock,ClipFluid};
pub use world::{Biome,DataHolder,TileFormat,Weather,GameRule,ChunkSnapshot,BlockEntity,BlockInventory,BlockSpec,BlockState,EntitySpawn, EntityFlag, DisplayTransformation, Entity, Projectile, ProjectileChange, World, WorldCreation, WorldEnvironment, WorldType, Worlds, Border, Location, Sound};
pub use world::{MapCursor,MapPacket,MapPatch,Maps};
pub use items::{CraftingEdit, Inventory, Item, MenuSlot, MenuSpec};
pub use manifest::{has_plugins,Platform};
pub use calcite_java_core::ProfileProperty;
pub use message::{Message, Style, message_tag};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Log {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    Console,
    Remote,
    Player(u128),
}

#[derive(Clone,Debug)]
pub enum Title {
    Clear{reset:bool},
    Show{title:Option<Message>,subtitle:Option<Message>,times:Option<[i32;3]>},
}

#[derive(Clone, Copy)]
pub struct Environment {
    pub version: &'static str,
    pub protocol: i32,
    pub data_version: i32,
    pub dye_color:fn(usize,bool)->i32,
    pub mix_dyes:fn(Option<i32>,&[i32])->i32,
    pub entity_layout: fn(usize)->Vec<MetadataField>,
    pub entity_fields: fn(&str) -> Vec<(&'static str, u8, &'static str)>,
    pub entity_traits: fn(usize) -> (&'static [&'static str],bool),
    pub registry: fn(&str) -> &'static [&'static str],
    pub entry_id: fn(&str, &str) -> Option<u32>,
    pub log: fn(Log, &str),
}

#[derive(Clone)]
pub struct DataPack {
    pub id: String,
    pub path: PathBuf,
    pub archive: Option<PackResource>,
}

#[derive(Clone)]
pub struct PackResource {
    pub prefix: String,
    pub metadata: String,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ChatCompletions{Add,Remove,Set}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Ban {
    pub name: String,
    pub created: i64,
    pub source: Option<String>,
    pub expires: Option<i64>,
    pub reason: Option<String>,
}

pub enum AdminList { Operators, Whitelist, Banned }

pub trait Smp {
    fn player_transfer(&self,player:u128,host:&str,port:i32)->bool;
    fn player_cookie(&self,player:u128,key:&str,data:Option<&[u8]>)->bool;
    fn spectator_target(&self,player:u128)->Option<u128>;
    fn set_spectator_target(&mut self,player:u128,target:Option<u128>)->bool;
    fn open_sign(&mut self,player:u128,world:usize,pos:[i32;3],front:bool)->bool;
    fn send_sign(&self,player:u128,location:Location,data:&calcite_nbt::Compound);
}

pub trait Profiles {
    fn can_see(&self, viewer: u128, subject: u128) -> bool;
    fn set_hidden(&mut self, viewer: u128, subject: u128, owner: usize, hidden: bool) -> bool;
    fn release_hidden(&mut self, owner: usize);
    fn online(&self) -> Vec<u128>;
    fn player_name(&self, id: u128) -> Option<String>;
    fn profile_id(&mut self, name: &str, cached_only: bool) -> Option<u128>;
    fn profile_name(&mut self, id: u128) -> Option<String>;
    fn profile_properties(&mut self,id:u128)->Vec<ProfileProperty>;
    fn set_profile_properties(&mut self,id:u128,properties:Vec<ProfileProperty>)->bool;
    fn signed_property(&self,payload:&[u8],signature:&[u8])->bool;
    fn player_directory(&self)->PathBuf;
    fn saved_players(&self) -> Vec<u128>;
    fn saved_location(&self, id: u128) -> Option<Location>;
    fn played_time(&self, id: u128, first: bool) -> Option<i64>;
    fn has_played_before(&self, id: u128) -> bool;
    fn game_mode(&self,id:u128,previous:bool)->Option<&'static str>;
    fn set_mode(&mut self,id:u128,mode:&str)->bool;
    fn affects_spawning(&self,id:u128)->bool;
    fn set_affects_spawning(&mut self,id:u128,affects:bool);
    fn update_list(&mut self,id:u128,name:Option<&Message>,order:i32)->bool;
    fn chat_completions(&self,id:u128,action:ChatCompletions,entries:&[&str])->bool;
    fn tab_list(&self,id:u128,header:&Message,footer:&Message)->bool;
    fn op_level(&self, id: u128) -> u8;
    fn is_op(&self, id: u128) -> bool { self.op_level(id) > 0 }
    fn set_op(&mut self, id: u128, name: String, enabled: bool);
    fn is_banned(&self, id: u128) -> bool;
    fn ban(&mut self, id: u128, ban: Ban) -> bool;
    fn pardon(&mut self, id: u128) -> bool;
    fn ban_entry(&self, id: u128) -> Option<Ban>;
    fn admin_profiles(&self, list:AdminList) -> Vec<(u128,String)>;
    fn ip_bans(&self) -> Vec<Ban>;
    fn ip_ban(&self,ip:&str)->Option<Ban>;
    fn ban_ip(&mut self, ban:Ban);
    fn pardon_ip(&mut self, ip:&str);
    fn is_whitelisted(&self, id: u128) -> bool;
    fn set_whitelisted(&mut self, id: u128, name: String, allowed: bool);
}

#[derive(Clone,Copy)]
pub enum CoordinateKind { Block, Fine, Offset, Flat(bool) }

pub struct Coordinates {
    pub consumed: usize,
    pub relative: [bool;3],
    pub position: Option<[f64;3]>,
}

pub struct Selection {
    pub consumed: usize,
    pub limit: i32,
    pub includes_entities: bool,
    pub current_entity: bool,
    pub targets: Vec<u128>,
}

#[derive(Default)]
pub struct ServerSettings<'a> {
    pub host: &'a str,
    pub port: i32,
    pub motd: &'a str,
    pub query_enabled:bool,
    pub query_port:i32,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub allow_flight: bool,
    pub enforce_secure_profile: bool,
    pub hardcore: bool,
    pub allowlist: bool,
    pub enforce_allowlist: bool,
    pub idle_timeout: i32,
    pub compression_threshold: i32,
    pub generate_structures: bool,
}

pub trait Server: Smp + Combat + Attributes + Inventory + Worlds + Profiles + Players + EntityData + Gameplay + scoreboard::Scoreboards + bossbars::BossBars {
    fn accept_local(&self, token: u128, remote: std::net::SocketAddr, stream: tokio::io::DuplexStream) -> std::io::Result<std::sync::Arc<PacketChannel>>;
    fn next_entity_id(&mut self) -> i32;
    fn encode_entity_packet(&self, packet: EntityPacket) -> Option<Vec<u8>>;
    fn entity_packets(&mut self, viewer: u128, packets: Vec<EntityPacket>, bundle: bool) -> bool;
    fn plugin_message(&mut self, to: u128, channel: &str, data: &[u8]);
    fn send(&mut self, to: Sender, text: &str);
    fn send_rich(&mut self, to: Sender, text: &Message, overlay: bool);
    fn send_title(&self,to:u128,title:&Title);
    fn show_dialog(&self, to: u128, dialog: &calcite_nbt::Tag);
    fn clear_dialog(&self, to: u128);
    fn send_resource_pack(&mut self, player: u128, id: u128, url: &str, hash: &str,
                          required: bool, prompt: Option<&Message>);
    fn remove_resource_pack(&mut self, player: u128, id: Option<u128>);
    fn server_resource_pack(&self) -> Option<(u128, String, String, bool, Option<String>)>;
    fn player_resource_pack_status(&self, player: u128) -> Option<(i32, Option<String>)>;
    fn ping(&self, id: u128) -> i32;
    fn default_game_mode(&self) -> &'static str;
    fn max_players(&self) -> i32;
    fn favicon(&self)->Option<String>;
    fn spawn_radius(&self)->i32;
    fn set_spawn_radius(&mut self,radius:i32);
    fn online_mode(&self) -> bool;
    fn reload_data(&mut self)->bool;
    fn resend_recipes(&self);
    fn save_players(&self);
    fn shutdown(&mut self);
    fn is_stopping(&self)->bool;
    fn settings(&self) -> ServerSettings<'_>;
    fn coordinates(&self,input:&str,kind:CoordinateKind,from:Option<Sender>)->Result<Coordinates,String>;
    fn select(&self,input:&str,single:bool,players_only:bool,from:Option<Sender>)->Result<Selection,String>;
    fn dispatch(&mut self, from: Sender, command: &str) -> bool;
}

struct Plugin {
    info: Manifest,
    data_dir: PathBuf,
    policy_name:String,
    instance: Value,
    bootstrapper: Value,
    context: Value,
    data_packs: Vec<DataPack>,
    delete_on_exit: Vec<PathBuf>,
    shutdown_hooks: Vec<Value>,
    drivers: Vec<Value>,
    login_timeout:i32,
    properties:Value,
    loaded: bool,
    enabled: bool,
}

pub struct Plugins {
    environment: Environment,
    plugins: Vec<Plugin>,
    names: HashMap<String, usize>,
    classes: Classes,
    heap: Heap,
    patterns: java::Patterns,
    network: java::Network,
    databases: java::Databases,
    open_files: Vec<std::sync::Weak<std::fs::File>>,
    bindings: Bindings,
    visible_worlds:usize,
    activation_order:Vec<usize>,
    stopping: bool,
    working_directory:Option<String>,
}
