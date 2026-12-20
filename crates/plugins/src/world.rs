#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    pub world: usize,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
}

impl Location{
    pub(crate) fn direction([yaw,pitch]:[f32;2])->[f64;3]{
        let (yaw,pitch)=(f64::from(yaw).to_radians(),f64::from(pitch).to_radians());
        [-pitch.cos()*yaw.sin(),-pitch.sin(),pitch.cos()*yaw.cos()]
    }
}

#[derive(Clone, Debug)]
pub struct World {
    pub flat:bool,
    pub noise_settings:Option<&'static str>,
    pub generates_structures:bool,
    pub weather:Weather,
    pub name: String,
    pub folder: std::path::PathBuf,
    pub key: String,
    pub uid: u128,
    pub seed: i64,
    pub min_y: i32,
    pub height: i32,
    pub logical_height: i32,
    pub sea_level: i32,
    pub time: i64,
    pub game_time: i64,
    pub difficulty: u8,
    pub hardcore: bool,
    pub pvp: bool,
    pub spawn: Location,
    pub border: Border,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldEnvironment {
    Normal,
    Nether,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldType {
    Normal,
    Flat,
    Amplified,
    LargeBiomes,
}

#[derive(Clone, Debug)]
pub struct WorldCreation {
    pub name: String,
    pub key: String,
    pub environment: WorldEnvironment,
    pub world_type: WorldType,
    pub generator_settings:String,
    pub seed: i64,
    pub generate_structures: bool,
    pub hardcore: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Border {
    pub center: [f64; 2],
    pub size: f64,
    pub damage: f64,
    pub buffer: f64,
    pub warning_distance: i32,
    pub warning_time: i32,
}

#[derive(Clone, Debug)]
pub struct Sound {
    pub name: String,
    pub source: i32,
    pub volume: f32,
    pub pitch: f32,
    pub seed: Option<i64>,
}

#[derive(Clone,Copy)]
pub struct DisplayTransformation{
    pub translation:[f32;3],
    pub left_rotation:[f32;4],
    pub scale:[f32;3],
    pub right_rotation:[f32;4],
}

#[derive(Clone,Copy)]
pub enum EntityFlag{
    Glowing,
    Invisible,
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub glowing:bool,
    pub invisible:bool,
    pub scale:f32,
    pub bounds:crate::Aabb,
    pub uuid: u128,
    pub id: i32,
    pub kind: &'static str,
    pub living: bool,
    pub alive: bool,
    pub name: String,
    pub vehicle: Option<u128>,
    pub passengers: Vec<u128>,
    pub tags: Vec<String>,
    pub velocity: [f64; 3],
    pub eye_height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projectile {
    pub owner: Option<u128>,
    pub left_owner: bool,
    pub shot: bool,
}

#[derive(Clone, Copy)]
pub enum ProjectileChange {
    Shooter(Option<u128>),
    LeftOwner(bool),
    Shot(bool),
}

pub struct EntitySpawn {
    pub id:i32,
    pub uuid:u128,
    pub kind:String,
    pub location:Location,
    pub persistent:bool,
    pub data:calcite_nbt::Compound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockInventory {
    pub vehicle:Option<u128>,
    pub world:usize,
    pub block:&'static str,
    pub first:[i32;3],
    pub second:Option<[i32;3]>,
    pub slots:usize,
}

impl BlockInventory{
    pub fn len(self)->usize{
        self.slots*(1+usize::from(self.second.is_some()))
    }

    pub fn is_empty(self)->bool{self.slots==0}

    pub fn slot(self,index:usize)->Option<([i32;3],usize)>{
        if index<self.slots{Some((self.first,index))}
        else if index<self.len(){Some((self.second?,index-self.slots))}
        else{None}
    }
}

pub struct BlockEntity {
    pub position:[i32;3],
    pub container:bool,
}

#[derive(Clone,Debug,Default)]
pub struct BlockSpec {
    pub properties:Vec<(&'static str,&'static [&'static str])>,
    pub hardness:f32,
    pub resistance:f32,
    pub friction:f32,
    pub full_cube:bool,
    pub air:bool,
    pub liquid:bool,
    pub opaque:bool,
    pub signal:bool,
    pub solid:bool,
    pub light:u8,
    pub break_on_push:bool,
    pub immovable:bool,
    pub random_ticks:bool,
    pub blocks_motion:bool,
    pub burnable:bool,
    pub flammable:bool,
    pub requires_tool:bool,
    pub replaceable:bool,
    pub block_entity:bool,
    pub gravity:bool,
}

#[derive(Clone)]
pub struct BlockState {
    pub id:u16,
    pub kind:&'static str,
    pub properties:Vec<(&'static str,&'static str)>,
    pub solid:bool,
    pub occluding:bool,
    pub light:u8,
}

pub trait ChunkSnapshot: std::fmt::Debug+Send+Sync {
    fn storage_size(&self)->usize;
    fn min_y(&self)->i32;
    fn height(&self)->i32;
    fn block_state_id(&self,pos:[i32;3])->u16;
    fn state(&self,pos:[i32;3])->BlockState;
    fn material(&self,pos:[i32;3])->&'static str;
    fn biome(&self,pos:[i32;3])->Option<&'static str>;
    fn quart_biome(&self,section_index:usize,qx:usize,qy:usize,qz:usize)->Option<&'static str>;
    fn heightmap_raw(&self,kind:&str)->Option<Vec<i64>>;
    fn highest_y(&self,x:usize,z:usize)->i32;
    fn empty(&self,section:i32)->bool;
    fn light(&self,pos:[i32;3],sky:bool)->i32;
}

#[derive(Clone,Copy)]
pub struct GameRule{
    pub name:&'static str,
    pub boolean:bool,
    pub default:i32,
    pub current:i32,
}

#[derive(Default,Clone,Copy,Debug)]
pub struct Weather{
    pub raining:bool,
    pub thundering:bool,
    pub clear_ticks:i32,
    pub rain_ticks:i32,
    pub thunder_ticks:i32,
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub enum TileFormat{Full,Components,Custom}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub enum DataHolder{
    Entity(u128),
    Chunk(usize,i32,i32),
    Tile(usize,[i32;3]),
    World(usize),
}

pub struct Biome {
    pub temperature:f32,
    pub downfall:f32,
    pub water_color:i32,
    pub foliage_color:Option<i32>,
    pub dry_foliage_color:Option<i32>,
    pub grass_color:Option<i32>,
}

pub struct MapCursor {
    pub kind: u32,
    pub x: i8,
    pub y: i8,
    pub rotation: i8,
    pub name: Option<crate::Message>,
}

pub struct MapPatch {
    pub x: u8,
    pub y: u8,
    pub width: u8,
    pub height: u8,
    pub colors: Vec<u8>,
}

pub struct MapPacket {
    pub id: i32,
    pub scale: i8,
    pub locked: bool,
    pub cursors: Option<Vec<MapCursor>>,
    pub patch: Option<MapPatch>,
}

pub trait Maps {
    fn map_colors(&self, id: i32) -> Option<Vec<u8>>;
    fn set_map_colors(&mut self, id: i32, colors: &[u8]) -> bool;
    fn map_cursors(&self, id: i32) -> Vec<MapCursor>;
    fn map_viewers(&self, id: i32) -> Vec<u128>;
    fn render_map(&mut self, id: i32, viewer: u128, colors: &[u8], cursors: Vec<MapCursor>) -> bool;
    fn send_map_patch(&mut self, viewer: u128, packet: MapPacket) -> bool;
    fn last_map_id(&self) -> i32;
    fn set_last_map_id(&mut self, id: i32);
    fn insert_map(&mut self, world: usize, id: i32, origin: [f64; 2], scale: i8, tracking: [bool; 2]) -> bool;
}

pub trait Worlds: Maps {
    fn save_world(&mut self,index:usize);
    fn world_loaded(&self, index: usize) -> bool;
    fn is_paused(&self)->bool;
    fn create_map(&mut self,world:usize)->Option<i32>;
    fn map_view(&self,id:i32)->Option<calcite_nbt::Compound>;
    fn update_map_view(&mut self,id:i32,view:&calcite_nbt::Compound)->bool;
    fn data_packs(&self)->Vec<calcite_nbt::Compound>;
    fn refresh_data_packs(&mut self);
    fn set_data_pack_enabled(&mut self,id:&str,enabled:bool)->bool;
    fn feature_flags(&self,all:bool)->Vec<&'static str>;
    fn set_weather(&mut self,weather:Weather);
    fn set_difficulty(&mut self,difficulty:u8);
    fn post_game_event(&mut self,world:usize,position:[f64;3],source:Option<u128>,event:&str)->bool;
    fn set_world_spawn(&mut self,location:Location)->bool;
    fn game_rules(&self)->Vec<GameRule>;
    fn change_rule(&mut self,name:&str,value:i32)->bool;
    fn persistent_values(&self, holder:DataHolder) -> Option<calcite_nbt::Compound>;
    fn set_persistent_values(&mut self, holder:DataHolder, data:calcite_nbt::Compound) -> bool;
    fn snapshot(&mut self,world:usize,x:i32,z:i32)->Option<std::sync::Arc<dyn ChunkSnapshot>>;
    fn trading_player(&self, uuid:u128) -> Option<u128>;
    fn merchant_offers(&mut self, uuid:u128) -> Option<calcite_nbt::Compound>;
    fn entity_snapshot(&self, uuid:u128) -> Option<calcite_nbt::Compound>;
    fn stage_entity(&mut self,entity:EntitySpawn)->bool;
    fn finish_spawn(&mut self,world:usize,id:i32,uuid:u128,accept:bool)->bool;
    fn orb_experience(&mut self,uuid:u128,amount:Option<i32>)->Option<i32>;
    fn dropped_item(&mut self,uuid:u128,item:Option<&crate::Item>)->Option<crate::Item>;
    fn remove_entity(&mut self,uuid:u128)->bool;
    fn set_entity_flag(&mut self,uuid:u128,flag:EntityFlag,on:bool)->bool;
    fn display_transformation(&self,uuid:u128)->Option<DisplayTransformation>;
    fn set_display_transformation(&mut self,uuid:u128,transformation:DisplayTransformation)->bool;
    fn change_tag(&mut self,uuid:u128,name:&str,adding:bool)->bool;
    fn projectile(&self, uuid: u128) -> Option<Projectile>;
    fn change_projectile(&mut self, uuid: u128, change: ProjectileChange) -> bool;
    fn entity(&self, uuid: u128) -> Option<Entity>;
    fn entity_trackers(&self, uuid: u128) -> Vec<u128>;
    fn entity_flags(&self, uuid: u128) -> Option<u8>;
    fn entity_persistent(&mut self, uuid: u128, set: Option<bool>) -> bool;
    fn frame_item(&mut self, uuid: u128, set: Option<&crate::Item>, sound: bool) -> Option<crate::Item>;
    fn frame_rotation(&mut self, uuid: u128, set: Option<i32>) -> Option<i32>;
    fn frame_fixed(&mut self, uuid: u128, set: Option<bool>) -> Option<bool>;
    fn hanging_face(&self, uuid: u128) -> Option<[i32; 3]>;
    fn set_hanging_face(&mut self, uuid: u128, face: [i32; 3], force: bool) -> bool;
    fn entities(&self, world: usize) -> Vec<u128>;
    fn nearby_entities(&self,world:usize,area:&crate::Aabb)->Vec<u128>;
    fn set_velocity(&mut self, uuid: u128, delta: [f64; 3]) -> bool;
    fn ride(&mut self, passenger: u128, vehicle: Option<u128>) -> bool;
    fn effect(&self, player: Option<u128>, loc: Location, kind: i32, data: i32, radius: Option<i32>);
    fn particles(&self,viewer:Option<u128>,world:usize,particles:&calcite_protocol::play::Particles<'_>);
    fn level_particles(&self,viewer:Option<u128>,world:usize,particles:&calcite_protocol::play::Particles<'_>)->i32;
    fn sound(&self, player: Option<u128>, loc: Location, sound: Sound);
    fn set_time(&mut self,index:usize,ticks:i64)->bool;
    fn world_count(&self) -> usize;
    fn can_unload_world(&self, index: usize) -> bool;
    fn unload_world(&mut self, index: usize, save: bool, skip: &[(i32, i32)]) -> bool;
    fn world(&self, index: usize) -> Option<World>;
    fn create_world(&mut self, _creation: &WorldCreation) -> Result<usize, String> {
        Err("this server cannot create worlds while running".into())
    }
    fn location(&self, player: u128) -> Option<Location>;
    fn teleport(&mut self, player: u128, location: Location,relative_flags:i32) -> bool;
    fn chunk_load_level(&self, index: usize, x: i32, z: i32) -> &'static str;
    fn loaded_chunks(&self, index: usize) -> Vec<(i32, i32)>;
    fn forced_chunks(&self,index:usize)->Vec<(i32,i32)>;
    fn is_forced(&self,index:usize,pos:(i32,i32))->bool;
    fn force_chunk(&mut self,index:usize,pos:(i32,i32),forced:bool);
    fn unload_chunk(&mut self,index:usize,pos:(i32,i32),save:bool,request:bool)->bool;
    fn generate_tree(&mut self,index:usize,pos:[i32;3],tree:&str)->bool;
    fn falling_block_state(&self,id:u16)->Option<calcite_nbt::Tag>;
    fn shoot_arrow(&mut self,uuid:u128,direction:[f64;3],speed:f32,spread:f32)->bool;
    fn generated_chunk(&self, index: usize, x: i32, z: i32) -> bool;
    fn has_chunk(&self, index: usize, x: i32, z: i32) -> bool;
    fn section_empty(&self,index:usize,x:i32,y:i32,z:i32)->bool;
    fn poll_chunk(&mut self, index: usize, x: i32, z: i32, generate: bool) -> Option<bool>;
    fn load_chunk(&mut self, index: usize, x: i32, z: i32, generate: bool) -> bool;
    fn block_entity(&mut self,world:usize,pos:[i32;3])->Option<BlockEntity>;
    fn block_light(&mut self,world:usize,pos:[i32;3])->Option<[i32;3]>;
    fn block_entities(&mut self,world:usize,x:i32,z:i32)->Vec<BlockEntity>;
    fn world_directory(&self)->&std::path::Path;
    fn biome_properties(&self,key:&str)->Option<Biome>;
    fn tag_entries(&self,registry:&str,name:&str)->Option<Vec<u32>>;
    fn tag_names(&self,registry:&str)->Vec<String>;
    fn container(&mut self,world:usize,pos:[i32;3],combined:bool)->Option<BlockInventory>;
    fn container_item(&mut self,container:BlockInventory,index:usize,unpack:bool)->Option<crate::Item>;
    fn set_container_item(&mut self,container:BlockInventory,index:usize,item:&crate::Item)->bool;
    fn clear_container(&mut self,world:usize,position:[i32;3])->bool;
    fn block_spec(&self,kind:&str)->Option<BlockSpec>;
    fn resolve_block(&self,definition:&str)->Option<BlockState>;
    fn clip_blocks(&self,index:usize,from:[f64;3],to:[f64;3],block:crate::ClipBlock,fluid:crate::ClipFluid,position:Option<[i32;3]>)->Option<crate::BlockHitResult>;
    fn block_shape(&mut self,index:usize,pos:[i32;3],collision:bool)->Option<Vec<crate::Aabb>>;
    fn block_loot(&mut self,world:usize,pos:[i32;3],tool:&crate::Item,breaker:Option<u128>)->Option<Vec<crate::Item>>;
    fn mining_experience(&mut self,world:usize,state:u16,tool:&crate::Item)->Option<i32>;
    fn block(&mut self, index: usize, position: [i32; 3]) -> Option<BlockState>;
    fn sign_editor(&mut self,index:usize,position:[i32;3])->Option<u128>;
    fn set_sign_editor(&mut self,index:usize,position:[i32;3],editor:Option<u128>)->bool;
    fn tile_data(&mut self,index:usize,position:[i32;3],format:TileFormat)->Option<calcite_nbt::Compound>;
    fn update_tile(&mut self,index:usize,position:[i32;3],data:&calcite_nbt::Compound,custom:bool)->bool;
    fn set_block(&mut self, index: usize, position: [i32; 3], state: u16, physics: bool, nbt: Option<&[u8]>) -> bool;
    fn notify_block(&mut self,index:usize,position:[i32;3],previous:u16,neighbors:bool,network:bool,validate:bool);
    fn send_block_change(&self,player:u128,location:Location,state:u16);
    fn highest_block(&mut self, index: usize, x: i32, z: i32) -> Option<i32>;
}
