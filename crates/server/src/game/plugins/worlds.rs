use calcite_data::{Block,BlockState};
use calcite_plugins::{DataHolder,BlockInventory,Item,Border, Entity, Location, World, Worlds};
use calcite_world::HeightmapKind;
use calcite_protocol::play;
use calcite_random::RandomSource;
use super::super::{send, sounds::{PlacedSound, SOUND_EVENTS}};

use super::Game;
use super::super::entities::{Behavior, hanging::{self, frame}};
use super::super::packs::{Pack,PackSource};
use super::super::commands::{Target, View, leave_vehicle, perform_teleport, vehicle_of};
use super::super::mounting::Mount;
use super::super::play::Relatives;
use crate::world::blocks::{UPDATE_ALL, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE};

pub(super) fn section_empty(chunk:&calcite_world::Chunk,y:i32)->bool{
    let index=y.saturating_sub(chunk.min_y>>4);
    chunk.sections.get(index as usize).is_none_or(|section|section.has_only_air())
}

pub(in crate::game) fn describe_block(state:BlockState)->calcite_plugins::BlockState{
    let block=state.block();
    calcite_plugins::BlockState{
        id:state.id(),
        kind:block.name(),
        properties:block.properties().filter_map(|property|{
            Some((property.name(),property.values()[state.value(property)?]))
        }).collect(),
        solid:state.is_solid(),
        occluding:state.light().can_occlude(),
        light:state.light().emission(),
    }
}

fn describe_tile(entity:&crate::world::block_entities::BlockEntity)->calcite_plugins::BlockEntity{
    calcite_plugins::BlockEntity{position:entity.pos,container:entity.items().is_some()}
}

fn pack_texts(pack:&Pack)->(calcite_nbt::Tag,calcite_nbt::Tag){
    let link=pack.chat_link(true);
    let parts=match &link{
        calcite_nbt::Tag::Compound(link)=>link.compound("hover_event").and_then(|event|event.compound("value")).and_then(|value|value.list("extra")),
        _=>None,
    };
    match parts{
        Some([title,_,description])=>(title.clone(),description.clone()),
        _=>(calcite_nbt::Tag::String(pack.id.clone()),calcite_nbt::Tag::String(String::new())),
    }
}

fn valid_chunk(x: i32, z: i32) -> bool {
    (-1_875_000..1_875_000).contains(&x) && (-1_875_000..1_875_000).contains(&z)
}

fn plugin_target(uuid: u128, player: Option<super::ConnectionId>, levels: &[crate::game::entities::Entities]) -> Option<Target> {
    player.map(Target::Player).or_else(|| {
        levels.iter().enumerate().find_map(|(world, store)| {
            store.entity_with_uuid(uuid).map(|id| Target::Entity(world, id))
        })
    })
}

#[test]
fn connected_player_remains_addressable_between_removal_and_respawn() {
    let levels = [crate::game::entities::Entities::default()];
    assert_eq!(plugin_target(42, Some(7), &levels), Some(Target::Player(7)));
    assert_eq!(plugin_target(42, None, &levels), None);
}

impl Game{
    pub(super) fn plugin_target(&self, uuid: u128) -> Option<Target> {
        plugin_target(uuid, self.player_by_uuid(uuid), &self.entities)
    }

    pub(super) fn plugin_level_at(&mut self,index:usize,pos:[i32;3])->Option<&mut crate::world::Level>{
        let level=self.shared.world.levels.get_mut(index)?;
        if !level.is_in_world_bounds(pos){return None;}
        level.load_chunk_at(pos);
        Some(level)
    }

    fn data_target(&self,uuid:u128)->Option<Target>{
        self.player_by_uuid(uuid).map(Target::Player).or_else(||self.target_by_uuid(uuid))
    }

    pub(super) fn hold_plugin_chunk(&mut self,index:usize,(x,z):(i32,i32))->bool{
        self.shared.world.levels[index].load_now((x,z),crate::world::chunk_map::ChunkStatus::Full);
        self.mark_ready_chunks();
        self.run_chunk_reports();
        self.shared.world.levels[index].loaded_chunk(x,z).is_some()
    }

    fn plugin_container_slot(&mut self,inventory:BlockInventory,slot:usize,unpack:bool)->Option<(&mut crate::world::Level,[i32;3],usize)>{
        let (pos,index)=inventory.slot(slot)?;
        let level=self.plugin_level_at(inventory.world,pos)?;
        if level.block(pos).block().name()!=inventory.block||level.container_items(pos)?.len()!=inventory.slots{return None;}
        if unpack{level.unpack_loot(pos,None);}
        Some((level,pos,index))
    }

    pub(super) fn load_plugin_spawns(&mut self){
        let world=&self.shared.world;
        self.plugin_spawns=world.levels.iter().map(|level|{
            let path=calcite_world::dimension_folder(&world.dir,&level.name).join("data");
            let tag=crate::world::saved_reads::read_saved(crate::log::SERVER_THREAD,&path,"calcite","spawn")?;
            calcite_world::Spawn::from_nbt(&tag).filter(|spawn|spawn.dimension==level.name)
        }).collect();
    }
}

impl Worlds for Game {
    fn is_paused(&self)->bool{
        let threshold=self.shared.properties.pause_when_empty_seconds.saturating_mul(20);
        threshold>0&&self.empty_ticks>=threshold
    }

    fn create_map(&mut self,world:usize)->Option<i32>{
        let spawn=self.world(world)?.spawn.position;
        let dimension=self.shared.world.levels.get(world)?.name.clone();
        let map=crate::world::maps::MapData::create_fresh(spawn[0].floor(),spawn[2].floor(),3,false,false,&dimension);
        Some(self.shared.world.maps.lock().create(map))
    }

    fn map_view(&self,id:i32)->Option<calcite_nbt::Compound>{
        let mut store=self.shared.world.maps.lock();
        let map=store.get(id)?;
        let mut view=calcite_nbt::Compound::new();
        view.insert("dimension".to_owned(),calcite_nbt::Tag::String(map.dimension.clone()));
        view.insert("xCenter".to_owned(),calcite_nbt::Tag::Int(map.center_x));
        view.insert("zCenter".to_owned(),calcite_nbt::Tag::Int(map.center_z));
        view.insert("scale".to_owned(),calcite_nbt::Tag::Byte(map.scale));
        view.insert("trackingPosition".to_owned(),calcite_nbt::Tag::Byte(map.tracking_position.into()));
        view.insert("unlimitedTracking".to_owned(),calcite_nbt::Tag::Byte(map.unlimited_tracking.into()));
        view.insert("locked".to_owned(),calcite_nbt::Tag::Byte(map.locked.into()));
        Some(view)
    }

    fn update_map_view(&mut self,id:i32,view:&calcite_nbt::Compound)->bool{
        let mut store=self.shared.world.maps.lock();
        let Some(map)=store.get(id) else{return false};
        if let Some(dimension)=view.string("dimension"){map.dimension=dimension.to_owned();}
        if let Some(x)=view.int("xCenter"){map.center_x=x;}
        if let Some(z)=view.int("zCenter"){map.center_z=z;}
        if let Some(scale)=view.byte("scale"){map.scale=scale;}
        if let Some(value)=view.boolean("trackingPosition"){map.tracking_position=value;}
        if let Some(value)=view.boolean("unlimitedTracking"){map.unlimited_tracking=value;}
        if let Some(value)=view.boolean("locked"){map.locked=value;}
        map.set_dirty();
        true
    }

    fn data_packs(&self)->Vec<calcite_nbt::Compound>{
        let repository=&self.packs.repository;
        repository.available().map(|pack|{
            let mut entry=calcite_nbt::Compound::new();
            let (title,description)=pack_texts(pack);
            let source=match pack.source{PackSource::BuiltIn=>"built_in",PackSource::Feature=>"feature",PackSource::World=>"world"};
            let features=pack.features.names().into_iter().map(|name|calcite_nbt::Tag::String(name.to_owned())).collect();
            entry.insert("id".to_owned(),calcite_nbt::Tag::String(pack.id.clone()));
            entry.insert("title".to_owned(),title);
            entry.insert("description".to_owned(),description);
            entry.insert("enabled".to_owned(),calcite_nbt::Tag::Byte(repository.is_selected(&pack.id).into()));
            entry.insert("compatible".to_owned(),calcite_nbt::Tag::Byte(pack.compatible.into()));
            entry.insert("source".to_owned(),calcite_nbt::Tag::String(source.to_owned()));
            entry.insert("features".to_owned(),calcite_nbt::Tag::List(features));
            entry
        }).collect()
    }

    fn refresh_data_packs(&mut self){
        self.packs.repository.reload();
    }

    fn set_data_pack_enabled(&mut self,id:&str,enabled:bool)->bool{
        let Some(pack)=self.packs.repository.pack(id).cloned() else{return false};
        if self.packs.repository.is_selected(id)==enabled{return true;}
        if !pack.features.is_subset_of(self.packs.features){return false;}
        if !enabled&&!pack.features.is_empty()&&pack.source==PackSource::Feature{return false;}
        let mut selected=self.packs.repository.selected_ids().to_vec();
        if enabled{pack.position.insert(&mut selected,pack.id.clone());}else{selected.retain(|known|*known!=pack.id);}
        self.reload_resources(selected)
    }

    fn save_world(&mut self,index:usize){
        self.save_plugin_world(index);
    }

    fn set_difficulty(&mut self,difficulty:u8){
        if self.shared.world.difficulty!=difficulty&&difficulty<=3{self.change_difficulty(difficulty);}
    }

    fn post_game_event(&mut self,world:usize,position:[f64;3],source:Option<u128>,event:&str)->bool{
        use crate::world::game_events::Context;
        let Some(event)=calcite_data::GameEvent::from_name(event) else{return false;};
        if !position.iter().all(|value|value.is_finite()&&value.abs()<30_000_000.0){return false;}
        let source=source.and_then(|id|self.source_of(world,id));
        let Some(level)=self.shared.world.levels.get_mut(world) else{return false;};
        level.game_event(event,position,Context::of(source,None));
        true
    }

    fn set_world_spawn(&mut self,location:Location)->bool{
        let world=&self.shared.world;
        let Some(level)=world.levels.get(location.world) else{return false};
        if !location.position.iter().all(|c|c.is_finite()&&c.abs()<30_000_000.0)
            ||!location.rotation.iter().all(|n|n.is_finite()){return false;}
        let block=location.position.map(|c|c.floor() as i32);
        let spawn=super::super::play::respawn_data(level.name.clone(),block,location.rotation);
        if location.world==world.respawn_level(){
            self.set_respawn_data(spawn);
        }else{
            let Some(slot)=self.plugin_spawns.get_mut(location.world) else{return false};
            let path=calcite_world::dimension_folder(&world.dir,&level.name).join("data");
            if let Err(error)=calcite_world::write_named_saved_data(&path,"calcite","spawn",spawn.to_nbt()){
                crate::log::error(&format!("Failed to save spawn for {}: {error}",level.name));
                return false;
            }
            *slot=Some(spawn);
        }
        true
    }

    fn level_particles(&self,viewer:Option<u128>,world:usize,particles:&play::Particles<'_>)->i32{
        if let Some(uuid)=viewer{
            self.send_level_particles(world,self.player_by_uuid(uuid),particles)
        }else{
            self.send_level_particles(world,self.in_game().map(|(id,_)|id),particles)
        }
    }

    fn particles(&self,viewer:Option<u128>,world:usize,particles:&play::Particles<'_>){
        let packet=play::level_particles(particles);
        if let Some(viewer)=viewer{
            if let Some(id)=self.player_by_uuid(viewer){send(&self.peers[&id].commands,packet);}
        }else if particles.override_limiter{
            self.send_forced_particles(world,particles.position,&packet);
        }else{
            self.broadcast_near(world,particles.position,32.,&packet);
        }
    }

    fn effect(&self, player: Option<u128>, loc: Location, kind: i32, data: i32, radius: Option<i32>) {
        let pos = loc.position.map(|c| c.floor() as i32);
        if let Some(player) = player {
            if let Some(id) = self.player_by_uuid(player) {
                send(&self.peers[&id].commands, play::level_event(kind, play::pack_position(pos), data, false));
            }
        } else if let Some(radius) = radius {
            let packet = play::level_event(kind, play::pack_position(pos), data, false);
            self.broadcast_near(loc.world, loc.position, f64::from(radius), &packet);
        } else {
            self.broadcast_level_event(loc.world, kind, pos, data);
        }
    }

    fn sound(&self, player: Option<u128>, loc: Location, sound: calcite_plugins::Sound) {
        let Some(level) = self.shared.world.levels.get(loc.world) else { return };
        let seed = sound.seed.unwrap_or_else(|| level.sound_seeds.borrow_mut().next_long());
        let params = play::Sound { source: sound.source, position: loc.position, volume: sound.volume, pitch: sound.pitch, seed };
        let packet = match calcite_data::entry_id(SOUND_EVENTS, &sound.name) {
            Some(id) => play::sound(id as i32, &params),
            None => match play::direct_sound(&sound.name, None, &params) {
                Ok(packet) => packet,
                Err(_) => return,
            },
        };
        if let Some(player) = player {
            if let Some(id) = self.player_by_uuid(player) { send(&self.peers[&id].commands, packet); }
        } else {
            self.send_sound(&PlacedSound {
                level: loc.world, position: loc.position, volume: sound.volume, range: None, packet,
            }, None);
        }
    }

    fn feature_flags(&self,all:bool)->Vec<&'static str>{
        if all {super::super::packs::Features::all()}else{self.packs.features}.names()
    }

    fn game_rules(&self)->Vec<calcite_plugins::GameRule>{
        use calcite_data::GameRuleKind;
        calcite_data::game_rules().iter().enumerate().filter_map(|(index,rule)|{
            let current=self.shared.world.rules.get(index)?.command_result();
            let (boolean,default)=match rule.kind{
                GameRuleKind::Bool{default}=>(true,i32::from(default)),
                GameRuleKind::Int(limits)=>(false,limits.default),
            };
            Some(calcite_plugins::GameRule{name:rule.name,boolean,default,current})
        }).collect()
    }

    fn change_rule(&mut self,name:&str,value:i32)->bool{
        use calcite_data::GameRuleKind;
        use calcite_world::RuleValue;
        let Some((index,rule))=calcite_data::game_rules().iter().enumerate().find(|(_,r)|r.name==name) else{return false};
        let Some(before)=self.shared.world.rules.get(index) else{return false};
        let after=match rule.kind{
            GameRuleKind::Bool{..} if matches!(value,0|1)=>RuleValue::Bool(value!=0),
            GameRuleKind::Int(limits) if limits.admits(value)=>RuleValue::Int(value),
            _=>return false,
        };
        if before!=after{self.set_game_rule(index,after);}
        true
    }

    fn set_weather(&mut self,weather:calcite_plugins::Weather){
        self.shared.world.weather.set(weather.clear_ticks,weather.rain_ticks,weather.thunder_ticks,weather.raining,weather.thundering);
    }

    fn set_time(&mut self,index:usize,ticks:i64)->bool{
        let Some(clock)=super::super::clocks::default_clock(&self.shared.world,index) else{return false;};
        self.modify_clock(clock,|state|{
            state.total_ticks=ticks;
            state.partial_tick=0.0;
        });
        true
    }

    fn world_loaded(&self, index: usize) -> bool {
        self.shared.world.levels.get(index).is_some_and(|level| !level.plugin_events.unloaded)
    }

    fn can_unload_world(&self, index: usize) -> bool {
        index != 0 && self.world_loaded(index) && self.shared.world.respawn_level() != index
            && self.shared.world.levels[index].runtime.is_some() && !self.shared.world.levels[index].handling_tick
            && self.entities[index].players_in_order().is_empty()
    }

    fn unload_world(&mut self, index: usize, save: bool, skip: &[(i32, i32)]) -> bool {
        if !self.can_unload_world(index) { return false; }
        if save {
            self.shared.world.skip_chunk_saves(index, skip);
            self.save_plugin_world(index);
        }
        self.shared.world.detach_level(index);
        self.entities[index] = crate::game::entities::Entities::sectioned();
        self.sights[index] = crate::game::Sightlines::new();
        self.plugin_spawns[index] = None;
        true
    }

    fn world_count(&self) -> usize {
        self.shared.world.levels.len()
    }

    fn create_world(&mut self, creation: &calcite_plugins::WorldCreation) -> Result<usize, String> {
        use calcite_plugins::{WorldEnvironment, WorldType};
        let dimension = match creation.environment {
            WorldEnvironment::Normal => "minecraft:overworld",
            WorldEnvironment::Nether => "minecraft:the_nether",
            WorldEnvironment::End => "minecraft:the_end",
        };
        let preset = match creation.world_type {
            WorldType::Normal => "minecraft:normal",
            WorldType::Flat => "minecraft:flat",
            WorldType::Amplified => "minecraft:amplified",
            WorldType::LargeBiomes => "minecraft:large_biomes",
        };
        self.create_level(&crate::world::created_levels::LevelRequest {
            key: &creation.key,
            name: &creation.name,
            dimension,
            preset,
            generator_settings:&creation.generator_settings,
            seed: creation.seed,
            generate_structures: creation.generate_structures,
            hardcore: creation.hardcore,
        })
    }

    fn world(&self, index: usize) -> Option<World> {
        if !self.world_loaded(index) { return None; }
        let source = &self.shared.world;
        let level = source.levels.get(index)?;
        let base = &source.data.level_name;
        let name = match (level.name.as_str(), &level.runtime) {
            (_, Some(runtime)) => runtime.name.clone(),
            ("minecraft:overworld", None) => base.clone(),
            ("minecraft:the_nether", None) => format!("{base}_nether"),
            ("minecraft:the_end", None) => format!("{base}_the_end"),
            (name, None) => name.replace(':', "_"),
        };
        let uid = calcite_java::uuid::name_uuid_from_bytes(format!("{}:{base}:{}", source.seed, level.name).as_bytes());
        let spawn = if source.respawn_level()==index{&source.respawn_data}else{
            self.plugin_spawns.get(index).and_then(Option::as_ref).unwrap_or(&source.respawn_data)
        };
        let kind = level.dimension_type;
        let time = super::super::clocks::default_clock(source,index)
            .map_or(source.data.game_time, |id| source.clocks.state(id).total_ticks);
        let border = &level.border;
        Some(World {
            flat: level.is_flat(), noise_settings: level.noise_settings_name(), generates_structures: level.generates_structures(),
            weather:calcite_plugins::Weather{
                raining:source.weather.raining(),thundering:source.weather.thundering(),
                clear_ticks:source.weather.clear_weather_time(),rain_ticks:source.weather.rain_time(),thunder_ticks:source.weather.thunder_time(),
            },
            folder: calcite_world::dimension_folder(&source.dir, &level.name),
            uid, name, key: level.name.clone(), seed: level.world_seed,
            min_y: kind.min_y, height: kind.height, logical_height: kind.logical_height,
            sea_level: level.sea_level, game_time: source.data.game_time, time,
            difficulty: source.difficulty, hardcore: level.runtime.as_ref().map_or(source.data.hardcore, |runtime| runtime.hardcore),
            pvp: source.rules.boolean(calcite_data::game_rule_ids::PVP),
            spawn: Location {
                world: index, position: [spawn.x, spawn.y, spawn.z].map(f64::from), rotation: [spawn.yaw, spawn.pitch],
            },
            border: Border {
                center: border.center().into(), size: border.size(), damage: border.damage_per_block(),
                buffer: border.safe_zone(), warning_distance: border.warning_blocks(), warning_time: border.warning_time(),
            },
        })
    }

    fn persistent_values(&self, holder: DataHolder) -> Option<calcite_nbt::Compound> {
        let levels=&self.shared.world.levels;
        let data = match holder {
            DataHolder::Entity(uuid)=>match self.view(self.data_target(uuid)?)? {
                View::Player(player) => player.plugin_values(),
                View::Entity(_,entity) => entity.plugin_values.as_deref(),
            },
            DataHolder::Chunk(level,x,z)=>levels.get(level)?.loaded_chunk(x,z)?.kept.plugin_values.as_deref(),
            DataHolder::Tile(level,pos)=>levels.get(level)?.block_entity(pos)?.plugin_values.as_deref(),
            DataHolder::World(level)=>Some(&levels.get(level)?.plugin_data.values),
        };
        Some(data.cloned().unwrap_or_default())
    }

    fn set_persistent_values(&mut self, holder: DataHolder, data: calcite_nbt::Compound) -> bool {
        let levels=&mut self.shared.world.levels;
        let uuid=match holder{
            DataHolder::Entity(uuid)=>uuid,
            DataHolder::Chunk(level,x,z)=>return levels.get_mut(level).is_some_and(|l|l.set_chunk_values((x,z),data)),
            DataHolder::Tile(level,pos)=>return levels.get_mut(level).is_some_and(|l|l.set_tile_values(pos,data)),
            DataHolder::World(level)=>return levels.get_mut(level).is_some_and(|l|l.plugin_data.set(data)),
        };
        match self.data_target(uuid) {
            Some(Target::Player(id)) => {
                let Some(player) = self.player_mut(id) else { return false };
                player.set_plugin_values(data);
            }
            Some(Target::Entity(level,id)) => {
                let Some(entity) = self.entities[level].get_mut(id) else { return false };
                entity.plugin_values = (!data.is_empty()).then(|| Box::new(data));
            }
            None => return false,
        }
        true
    }

    fn trading_player(&self, uuid:u128) -> Option<u128> {
        use super::super::entities::mob;
        let Target::Entity(level,id)=self.target_by_uuid(uuid)? else{return None};
        let entity=self.entities[level].get(id)?;
        let trader=mob::villager_of(entity).and_then(|v|v.trading_player)
            .or_else(||mob::wandering_trader::trader_of(entity)?.trading_player)?;
        self.in_game().find_map(|(_,p)|(p.entity_id()==trader).then_some(p.uuid()))
    }

    fn merchant_offers(&mut self, uuid:u128) -> Option<calcite_nbt::Compound> {
        let Target::Entity(level,id)=self.target_by_uuid(uuid)? else{return None};
        self.ensure_villager_offers(level,id);
        self.entity_snapshot(uuid)?.compound("Offers").cloned()
    }

    fn entity_snapshot(&self, uuid:u128) -> Option<calcite_nbt::Compound> {
        let Target::Entity(world, id) = self.target_by_uuid(uuid)? else { return None };
        self.entities[world].get(id)?.save_alone()
    }

    fn stage_entity(&mut self,mut spawn:calcite_plugins::EntitySpawn)->bool{
        let level=spawn.location.world;
        let Some(kind)=calcite_data::entity_type_id(&spawn.kind) else{return false;};
        let position=spawn.location.position;
        if !self.world_loaded(level)||!calcite_data::entity_types()[kind].summon
            ||!position.iter().all(|n|n.is_finite())||!spawn.location.rotation.into_iter().all(f32::is_finite)
            ||!self.shared.world.levels[level].is_in_world_bounds(position.map(|n|n.floor() as i32))
            ||self.target_by_uuid(spawn.uuid).is_some()||self.entities[level].member(spawn.id).is_some(){
            return false;
        }
        use calcite_nbt::Tag;
        spawn.data.insert("id".into(),Tag::String(spawn.kind));
        spawn.data.insert("UUID".into(),Tag::from_uuid(spawn.uuid));
        spawn.data.insert("Rotation".into(),Tag::List(spawn.location.rotation.into_iter().map(Tag::Float).collect()));
        let Some(mut entity)=super::super::entities::load_reserved(kind,spawn.id,&spawn.data,position,&mut self.shared) else{return false;};
        if entity.removed||entity.uuid!=spawn.uuid{return false;}
        entity.persistent=spawn.persistent;
        let [x,_,z]=position.map(|n|n.floor() as i32);
        self.hold_plugin_chunk(level,(x>>4,z>>4)) && self.admit_entity(level,entity,None).is_some()
    }

    fn finish_spawn(&mut self,level:usize,id:i32,uuid:u128,accept:bool)->bool{
        let Some(entity)=self.entities[level].get(id).filter(|e|e.uuid==uuid) else{return false};
        if !accept || entity.removed {
            self.entities[level].forget(id);
            return false;
        }
        self.start_admitted(level,id,None);
        true
    }

    fn display_transformation(&self,uuid:u128)->Option<calcite_plugins::DisplayTransformation>{
        let Target::Entity(level,id)=self.target_by_uuid(uuid)? else{return None};
        let found=super::super::entities::display::transformation(self.entities[level].get(id)?)?;
        Some(calcite_plugins::DisplayTransformation{translation:found.translation,left_rotation:found.left_rotation,scale:found.scale,right_rotation:found.right_rotation})
    }

    fn set_display_transformation(&mut self,uuid:u128,change:calcite_plugins::DisplayTransformation)->bool{
        let Some(Target::Entity(level,id))=self.target_by_uuid(uuid) else{return false};
        let Some(entity)=self.entities[level].get_mut(id) else{return false};
        let transformation=super::super::entities::display::Transformation{translation:change.translation,left_rotation:change.left_rotation,scale:change.scale,right_rotation:change.right_rotation};
        super::super::entities::display::transform(entity,&transformation)
    }

    fn set_entity_flag(&mut self,uuid:u128,flag:calcite_plugins::EntityFlag,on:bool)->bool{
        use super::super::entities::{Behavior,GLOWING_FLAG,INVISIBLE_FLAG,mob::MobKind};
        match self.target_by_uuid(uuid){
            Some(Target::Player(id))=>{
                let Some(player)=self.player_mut(id) else{return false;};
                player.set_entity_flag(flag,on);
            }
            Some(Target::Entity(level,id))=>{
                let Some(entity)=self.entities[level].member_or_limb_mut(id)else{return false;};
                match flag{
                    calcite_plugins::EntityFlag::Glowing=>{
                        entity.glowing_tag=on;
                        let effect=matches!(&entity.behavior,Behavior::Mob(mob) if mob.living.effects.has(calcite_data::effect_ids::GLOWING));
                        entity.data.set_flag(GLOWING_FLAG,on||effect);
                    }
                    calcite_plugins::EntityFlag::Invisible=>{
                        if let Behavior::Mob(mob)=&mut entity.behavior&&let MobKind::ArmorStand(stand)=&mut mob.kind{
                            stand.set_invisible(&mut entity.data,on);
                        }else{entity.data.set_flag(INVISIBLE_FLAG,on);}
                    }
                }
            }
            None=>return false,
        }
        true
    }

    fn change_tag(&mut self,uuid:u128,name:&str,adding:bool)->bool{
        if name.len()>32767{return false;}
        self.target_by_uuid(uuid).and_then(|target|self.change_entity_tag(target,name,adding)).unwrap_or(false)
    }

    fn orb_experience(&mut self,uuid:u128,amount:Option<i32>)->Option<i32>{
        let Target::Entity(world,id)=self.target_by_uuid(uuid)? else{return None};
        let entity=self.entities[world].member_or_limb_mut(id)?;
        let super::super::entities::Behavior::Orb(orb)=&mut entity.behavior else{return None};
        if let Some(amount)=amount{orb.set_value(amount,&mut entity.data);}
        Some(orb.value)
    }

    fn dropped_item(&mut self,uuid:u128,item:Option<&Item>)->Option<Item>{
        let Target::Entity(world,id)=self.target_by_uuid(uuid)? else{return None};
        let entity=self.entities[world].member_or_limb_mut(id)?;
        let super::super::entities::Behavior::Item(state)=&mut entity.behavior else{return None};
        if let Some(item)=item{state.set_stack(&mut entity.data,item.stack()?);}
        Item::from_stack(&state.stack)
    }

    fn remove_entity(&mut self,uuid:u128)->bool{
        let Some(Target::Entity(level,id))=self.target_by_uuid(uuid) else{return false;};
        self.discard_entity(level,id);
        true
    }

    fn projectile(&self, uuid: u128) -> Option<calcite_plugins::Projectile> {
        let Target::Entity(world, id) = self.target_by_uuid(uuid)? else { return None };
        super::projectile::read(self.entities[world].get(id)?)
    }

    fn change_projectile(&mut self, uuid: u128, change: calcite_plugins::ProjectileChange) -> bool {
        let Some(Target::Entity(world, id)) = self.target_by_uuid(uuid) else { return false };
        let owner = if let calcite_plugins::ProjectileChange::Shooter(Some(owner)) = change {
            let Some(view) = self.plugin_target(owner).and_then(|target| self.view(target)) else { return false };
            if !view.is_living() { return false; }
            Some(view.entity_id())
        } else { None };
        self.entities[world].get_mut(id).is_some_and(|entity| super::projectile::update(entity, change, owner))
    }

    fn entity_trackers(&self, uuid: u128) -> Vec<u128> {
        let Some(target) = self.plugin_target(uuid) else { return Vec::new() };
        let (level, id) = match target {
            Target::Entity(level, id) => (level, id),
            Target::Player(connection) => {
                let Some(player) = self.player(connection) else { return Vec::new() };
                (player.level_index(), player.entity_id())
            }
        };
        self.sights[level].trackers(id).iter().filter_map(|&id| self.player(id).map(|p| p.uuid())).collect()
    }

    fn entity_flags(&self, uuid: u128) -> Option<u8> {
        Some(match self.plugin_target(uuid)? {
            Target::Entity(level, id) => self.entities[level].get(id)?.data.byte(super::super::entities::FLAGS),
            Target::Player(id) => self.player(id)?.plugin_flags(),
        })
    }

    fn entity_persistent(&mut self, uuid: u128, set: Option<bool>) -> bool {
        let Some(target) = self.plugin_target(uuid) else { return false };
        let Target::Entity(level, id) = target else { return true };
        let Some(entity) = self.entities[level].get_mut(id) else { return false };
        if let Some(persistent) = set { entity.persistent = persistent; }
        entity.persistent
    }

    fn frame_item(&mut self, uuid: u128, set: Option<&Item>, sound: bool) -> Option<Item> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else { return None };
        let entity = self.entities[level].get_mut(id)?;
        let Behavior::Frame(state) = &entity.behavior else { return None };
        let Some(item) = set else { return Item::from_stack(&state.stack) };
        let stack = if item.is_empty() { calcite_items::ItemStack::new(0, 0, Default::default()) } else { item.stack()? };
        let previous = state.stack.clone();
        let position = entity.body.position;
        let mut effects = frame::set_item(entity, stack, true);
        if !sound { effects.retain(|effect| !matches!(effect, super::super::entities::Effect::Sound(..))); }
        self.reload_frame(level, id, Some(previous));
        self.apply_entity_effects(level, id, position, effects);
        Some(item.clone())
    }

    fn frame_rotation(&mut self, uuid: u128, set: Option<i32>) -> Option<i32> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else { return None };
        let entity = self.entities[level].get_mut(id)?;
        if !matches!(entity.behavior, Behavior::Frame(_)) { return None }
        let Some(rotation) = set else { return Some(frame::rotation(entity)) };
        let position = entity.body.position;
        let effects = frame::set_rotation(entity, rotation, true);
        self.apply_entity_effects(level, id, position, effects);
        Some(rotation)
    }

    fn frame_fixed(&mut self, uuid: u128, set: Option<bool>) -> Option<bool> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else { return None };
        let Behavior::Frame(frame) = &mut self.entities[level].get_mut(id)?.behavior else { return None };
        if let Some(fixed) = set { frame.fixed = fixed; }
        Some(frame.fixed)
    }

    fn hanging_face(&self, uuid: u128) -> Option<[i32; 3]> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else { return None };
        Some(hanging::hanging(self.entities[level].get(id)?)?.direction.offset())
    }

    fn set_hanging_face(&mut self, uuid: u128, face: [i32; 3], force: bool) -> bool {
        let Some(Target::Entity(level, id)) = self.plugin_target(uuid) else { return false };
        let Some(direction) = calcite_data::Direction::ALL.into_iter().find(|dir| dir.offset() == face) else { return false };
        let Some(entity) = self.entities[level].get_mut(id) else { return false };
        let Some(old) = hanging::hanging(entity).map(|state| state.direction) else { return false };
        if !hanging::set_direction(entity, direction) { return false; }
        if !force && let Some(entity) = self.entities[level].get(id)
            && !hanging::survives(entity, &self.shared.world, level, &self.entities[level]) {
            if let Some(entity) = self.entities[level].get_mut(id) { hanging::set_direction(entity, old); }
            return false;
        }
        self.sync_frame(level, id);
        true
    }

    fn entity(&self, uuid: u128) -> Option<Entity> {
        let target = self.plugin_target(uuid)?;
        let view = self.view(target)?;
        let (passengers, velocity,scale,(glowing,invisible)) = match view {
            View::Player(player) => (Vec::new(), player.velocity(),player.attributes().scale(),player.plugin_appearance()),
            View::Entity(level, entity) => {
                let passengers = entity.passengers.iter().filter_map(|&id| {
                    let member = self.entities[level].member(id)?;
                    Some(self.view(Target::of(level, member))?.uuid())
                }).collect();
                let scale=match &entity.behavior{
                    super::super::entities::Behavior::Mob(mob)=>mob.scale(),
                    _=>1.0,
                };
                (passengers, entity.body.delta,scale,(entity.glowing_tag,entity.data.flag(super::super::entities::INVISIBLE_FLAG)))
            }
        };
        let vehicle = vehicle_of(self, target).and_then(|v| self.view(v)).map(|v| v.uuid());
        Some(Entity { uuid,scale,glowing,invisible,bounds:view.bounding_box(&self.shared), id: view.entity_id(), kind: view.type_name(), name: view.plain_name(),
            living: view.is_living(), alive: view.is_alive(), eye_height: view.eye_height(&self.shared),
            tags: view.tags().into_iter().map(str::to_string).collect(), passengers, vehicle, velocity })
    }

    fn nearby_entities(&self,world:usize,area:&calcite_plugins::Aabb)->Vec<u128>{
        let Some(store)=self.entities.get(world)else{return Vec::new()};
        store.members_near(area).into_iter().filter_map(|member|{
            let view=self.view(Target::of(world,member))?;
            area.intersects(&view.bounding_box(&self.shared)).then(||view.uuid())
        }).collect()
    }

    fn entities(&self, world: usize) -> Vec<u128> {
        let Some(store) = self.entities.get(world) else { return Vec::new() };
        store.members_with_entities().filter_map(|(member, _)| self.view(Target::of(world, member)).map(|v| v.uuid())).collect()
    }

    fn set_velocity(&mut self, uuid: u128, delta: [f64; 3]) -> bool {
        match self.target_by_uuid(uuid) {
            Some(Target::Player(id)) => {
                let Some(player) = self.player_mut(id) else { return false };
                player.set_velocity(delta);
            }
            Some(Target::Entity(level, id)) => {
                self.pull_member(level, id, delta);
                self.sync_member_velocity(level, id);
            }
            None => return false,
        }
        true
    }

    fn ride(&mut self, passenger: u128, vehicle: Option<u128>) -> bool {
        let Some(target) = self.target_by_uuid(passenger) else { return false };
        let current = vehicle_of(self, target);
        if let Some(uuid) = vehicle {
            let Some(Target::Entity(level, carrier)) = self.target_by_uuid(uuid) else { return false };
            if current.is_some() || passenger == uuid || self.view(target).is_none_or(|v| v.level() != level) {
                return false;
            }
            match target {
                Target::Player(id) => self.start_player_riding(id, carrier, Mount::Command),
                Target::Entity(_, id) => {
                    if self.entities[level].root_vehicle(carrier) == id { return false; }
                    self.start_riding_entity(level, id, carrier);
                    vehicle_of(self, target).is_some()
                }
            }
        } else if let Some(current) = current {
            leave_vehicle(self, target, current);
            true
        } else {
            false
        }
    }

    fn location(&self, id: u128) -> Option<Location> {
        let view = self.view(self.plugin_target(id)?)?;
        Some(Location { world: view.level(), position: view.position(), rotation: view.rotation() })
    }

    fn teleport(&mut self, player: u128, location: Location,relative_flags:i32) -> bool {
        let Some(target) = self.target_by_uuid(player) else { return false };
        if location.world >= self.world_count() || !location.position.into_iter().all(f64::is_finite)
            || !location.rotation.into_iter().all(f32::is_finite) { return false; }
        let Some(flags)=Relatives::from_bits(relative_flags)else{return false};
        perform_teleport(self, (target, location.world), location.position, flags, location.rotation).is_ok()
    }

    fn chunk_load_level(&self, index: usize, x: i32, z: i32) -> &'static str {
        use crate::world::chunk_map::FullStatus;
        let Some(level) = self.shared.world.levels.get(index) else { return "UNLOADED" };
        if level.loaded_chunk(x, z).is_none() { return "UNLOADED"; }
        match level.chunk_map.full_status((x, z)) {
            FullStatus::Inaccessible => "INACCESSIBLE",
            FullStatus::Full => "BORDER",
            FullStatus::BlockTicking => "TICKING",
            FullStatus::EntityTicking => "ENTITY_TICKING",
        }
    }

    fn forced_chunks(&self,index:usize)->Vec<(i32,i32)>{
        self.shared.world.levels[index].chunk_map.forced()
    }

    fn is_forced(&self,index:usize,pos:(i32,i32))->bool{
        self.shared.world.levels[index].chunk_map.is_forced(pos)
    }

    fn force_chunk(&mut self,index:usize,pos:(i32,i32),forced:bool){
        if valid_chunk(pos.0,pos.1) && self.shared.world.levels[index].chunk_map.set_forced(pos,forced) && forced {
            self.shared.world.load_full_now(index,&[pos]);
            self.add_worldgen_entities(index);
        }
    }

    fn unload_chunk(&mut self,index:usize,pos:(i32,i32),save:bool,request:bool)->bool{
        if !valid_chunk(pos.0,pos.1){return false;}
        let unloaded=self.shared.world.unload_requested(index,pos,save,request);
        self.run_chunk_reports();
        unloaded
    }

    fn generate_tree(&mut self,index:usize,pos:[i32;3],tree:&str)->bool{
        self.plugin_level_at(index,pos).is_some_and(|level|level.generate_tree(tree,pos))
    }

    fn falling_block_state(&self,id:u16)->Option<calcite_nbt::Tag>{
        let state=calcite_data::BlockState::from_id(id)?;
        (!state.is_air()).then(||super::super::entities::states::encode_state(state))
    }

    fn shoot_arrow(&mut self,uuid:u128,direction:[f64;3],speed:f32,spread:f32)->bool{
        let Some(Target::Entity(world,id))=self.target_by_uuid(uuid)else{return false};
        let Some(entity)=self.entities[world].get_mut(id)else{return false};
        super::super::entities::projectile::shoot(entity,direction,speed,spread);
        true
    }

    fn loaded_chunks(&self, index: usize) -> Vec<(i32, i32)> {
        self.shared.world.levels.get(index).map_or_else(Vec::new, |level| level.chunk_map.full_level_chunks())
    }

    fn generated_chunk(&self, index: usize, x: i32, z: i32) -> bool {
        valid_chunk(x, z) && self.shared.world.levels.get(index).is_some_and(|level| level.is_chunk_generated((x, z)))
    }

    fn has_chunk(&self, index: usize, x: i32, z: i32) -> bool {
        self.shared.world.levels.get(index).is_some_and(|level| level.loaded_chunk(x, z).is_some())
    }

    fn section_empty(&self,index:usize,x:i32,y:i32,z:i32)->bool{
        self.shared.world.levels.get(index).and_then(|level|level.loaded_chunk(x,z))
            .is_none_or(|chunk|section_empty(chunk,y))
    }

    fn poll_chunk(&mut self, index: usize, x: i32, z: i32, generate: bool) -> Option<bool> {
        if !valid_chunk(x, z) { return Some(false); }
        let Some(level) = self.shared.world.levels.get_mut(index) else { return Some(false) };
        level.poll_chunk((x, z), generate)
    }

    fn load_chunk(&mut self, index: usize, x: i32, z: i32, generate: bool) -> bool {
        if !valid_chunk(x, z) { return false; }
        let Some(level) = self.shared.world.levels.get(index) else { return false };
        if generate || level.is_chunk_generated((x, z)) { return self.hold_plugin_chunk(index,(x,z)); }
        level.loaded_chunk(x, z).is_some()
    }

    fn snapshot(&mut self,world:usize,x:i32,z:i32)->Option<std::sync::Arc<dyn calcite_plugins::ChunkSnapshot>>{
        if !valid_chunk(x,z){return None;}
        let level=self.shared.world.levels.get_mut(world)?;
        level.load_chunk((x,z));
        Some(super::snapshot::capture(level.loaded_chunk(x,z)?))
    }

    fn block_entity(&mut self,world:usize,pos:[i32;3])->Option<calcite_plugins::BlockEntity>{
        self.plugin_level_at(world,pos)?.block_entity(pos).map(describe_tile)
    }

    fn block_light(&mut self,world:usize,pos:[i32;3])->Option<[i32;3]>{
        use crate::world::LightReader;
        use calcite_lighting::LightLayer;
        let level=self.plugin_level_at(world,pos)?;
        Some([level.brightness(LightLayer::Block,pos),level.brightness(LightLayer::Sky,pos),level.max_local_raw_brightness(pos)])
    }

    fn block_entities(&mut self,world:usize,x:i32,z:i32)->Vec<calcite_plugins::BlockEntity>{
        let Some(level)=self.shared.world.levels.get_mut(world) else{return Vec::new()};
        if !valid_chunk(x,z){return Vec::new();}
        level.load_chunk((x,z));
        level.chunk_block_entities((x,z)).into_iter().map(describe_tile).collect()
    }

    fn world_directory(&self)->&std::path::Path{&self.shared.world.dir}

    fn biome_properties(&self,key:&str)->Option<calcite_plugins::Biome>{
        let (_,data)=calcite_registries::elements("minecraft:worldgen/biome").iter().find(|(id,_)|id==key)?;
        let climate=data.field(0)?;
        let effects=data.field(2)?;
        Some(calcite_plugins::Biome{
            temperature:climate.field(1)?.float(),
            downfall:climate.field(3)?.float(),
            water_color:effects.field(0)?.int(),
            foliage_color:effects.field(1).map(|color|color.int()),
            dry_foliage_color:effects.field(2).map(|color|color.int()),
            grass_color:effects.field(3).map(|color|color.int()),
        })
    }

    fn tag_entries(&self,registry:&str,name:&str)->Option<Vec<u32>>{
        calcite_data::tags().get(registry,name).map(<[u32]>::to_vec)
    }

    fn tag_names(&self,registry:&str)->Vec<String>{
        calcite_data::tags().names(registry).map(str::to_owned).collect()
    }

    fn container(&mut self,world:usize,pos:[i32;3],combined:bool)->Option<BlockInventory>{
        use crate::world::blocks::{ChestHalves,chest_halves};
        let level=self.plugin_level_at(world,pos)?;
        let state=level.block(pos);
        let slots=level.container_items(pos)?.len();
        let block=state.block().name();
        let (first,second)=if combined&&matches!(block,"minecraft:chest"|"minecraft:trapped_chest"){
            match chest_halves(level,state,pos,|_|false)?{
                ChestHalves::Double(a,b)=>(a,Some(b)),
                ChestHalves::Single(a)=>(a,None)
            }
        }else{(pos,None)};
        Some(BlockInventory{world,block,first,second,slots,vehicle:None})
    }

    fn container_item(&mut self,inventory:BlockInventory,slot:usize,unpack:bool)->Option<Item>{
        if let Some(uuid)=inventory.vehicle{
            let id=self.entities.get(inventory.world)?.entity_with_uuid(uuid)?;
            let level=self.shared.world.levels.get_mut(inventory.world)?;
            if unpack{level.unpack_entity_chest(id);}
            return Item::from_stack(level.entity_chest(id)?.items.get(slot)?.as_ref()?);
        }
        let (level,pos,index)=self.plugin_container_slot(inventory,slot,unpack)?;
        Item::from_stack(level.container_items(pos)?.get(index)?.as_ref()?)
    }

    fn set_container_item(&mut self,inventory:BlockInventory,slot:usize,item:&Item)->bool{
        let stack=item.stack();
        if !item.is_empty()&&stack.is_none(){return false;}
        if let Some(uuid)=inventory.vehicle{
            let Some(id)=self.entities.get(inventory.world).and_then(|s|s.entity_with_uuid(uuid)) else{return false};
            let level=&mut self.shared.world.levels[inventory.world];
            level.unpack_entity_chest(id);
            let Some(target)=level.entity_chest_mut(id).and_then(|c|c.items.get_mut(slot)) else{return false};
            *target=stack;
            return true;
        }
        let Some((level,pos,index))=self.plugin_container_slot(inventory,slot,true)else{return false;};
        level.set_container_item(pos,index,stack);
        level.send_block_updated(pos);
        true
    }

    fn clear_container(&mut self,index:usize,pos:[i32;3])->bool{
        let Some(level)=self.plugin_level_at(index,pos) else{return false;};
        let Some(items)=level.container_items_mut(pos) else{return false;};
        items.fill(None);
        if let Some(container)=level.block_entity_mut(pos).and_then(|entity|entity.container_mut()) {
            container.loot=None;
        }
        level.block_entity_changed(pos);
        level.send_block_updated(pos);
        true
    }

    fn block_spec(&self,kind:&str)->Option<calcite_plugins::BlockSpec>{
        use calcite_data::PushReaction;
        use calcite_worldgen::feature::traits::{ignite_odds,ignited_by_lava};
        let block=Block::from_name(kind)?;
        let state=block.default_state();
        Some(calcite_plugins::BlockSpec{
            properties:block.properties().map(|p|(p.name(),p.values())).collect(),
            hardness:block.destroy_time(),
            resistance:block.explosion_resistance(),
            friction:state.friction(),
            full_cube:state.is_collision_shape_full_block(),
            air:state.is_air(),
            liquid:state.is_liquid(),
            opaque:state.is_solid_render(),
            signal:state.is_signal_source(),
            solid:state.is_solid(),
            light:state.light().emission(),
            break_on_push:block.push_reaction()==PushReaction::Popped,
            immovable:block.push_reaction()==PushReaction::Immoveable,
            random_ticks:state.is_randomly_ticking(),
            blocks_motion:state.blocks_motion_in_heightmap()&&!state.is_liquid(),
            burnable:ignite_odds(block)>0,
            flammable:ignited_by_lava(block),
            requires_tool:block.requires_correct_tool(),
            replaceable:block.is_replaceable(),
            block_entity:state.has_block_entity(),
            gravity:calcite_worldgen::template::classes::is_falling_block(block),
        })
    }

    fn resolve_block(&self,definition:&str)->Option<calcite_plugins::BlockState>{
        if let Some(block)=Block::from_name(definition){return Some(describe_block(block.default_state()));}
        if definition.contains('{')||definition.len()>4096{return None;}
        let mut reader=calcite_brigadier::StringReader::new(definition);
        let input=super::super::commands::parse_block_input(&mut reader).ok()?;
        reader.remaining().is_empty().then(||describe_block(input.state))
    }

    fn clip_blocks(&self,index:usize,from:[f64;3],to:[f64;3],block:calcite_plugins::ClipBlock,fluid:calcite_plugins::ClipFluid,position:Option<[i32;3]>)->Option<calcite_plugins::BlockHitResult>{
        let level=self.shared.world.levels.get(index)?;
        if let Some(pos)=position{
            return calcite_physics::clip_block(level,&calcite_physics::ClipContext{from,to,block,fluid,collision:&calcite_physics::CollisionContext::empty()},pos);
        }
        let hit=level.clip_with(from,to,block,fluid);
        (!hit.miss).then_some(hit)
    }

    fn block_shape(&mut self,index:usize,pos:[i32;3],collision:bool)->Option<Vec<calcite_physics::Aabb>>{
        let level=self.plugin_level_at(index,pos)?;
        let block=level.block(pos);
        let shape=if collision{
            calcite_physics::block_collision_shape(block,&*level,pos)
        }else{
            calcite_physics::outline_shape(block,&*level,pos,&calcite_physics::CollisionContext::empty())
        };
        Some(if shape.is_empty(){Vec::new()}else if collision{shape.boxes().collect()}else{vec![shape.bounds()]})
    }

    fn block_loot(&mut self,world:usize,pos:[i32;3],tool:&Item,breaker:Option<u128>)->Option<Vec<Item>>{
        use crate::world::drops::LootBreaker;
        let params=breaker.and_then(|uuid| self.target_by_uuid(uuid)).and_then(|target|self.loot_facts(target))
            .map(|this|calcite_loot::EntityParams{this,..Default::default()});
        let source=params.as_ref().map_or(LootBreaker::Nobody,LootBreaker::Known);
        let level=self.plugin_level_at(world,pos)?;
        let state=level.block(pos);
        let stack=tool.stack();
        if !super::super::play::mining::correct_tool(state,stack.as_ref()){return Some(Vec::new());}
        let tool=stack.unwrap_or_else(||calcite_items::ItemStack::new(0,0,Default::default()));
        let tile=level.block_entity(pos).map(|v|v.loot());
        let drops=level.block_loot(state,pos,&tool,source,tile.as_ref()).ok()?;
        Some(drops.iter().filter_map(Item::from_stack).collect())
    }

    fn mining_experience(&mut self,world:usize,state:u16,tool:&Item)->Option<i32>{
        let stack=tool.stack().unwrap_or_else(||calcite_items::ItemStack::new(0,0,Default::default()));
        let rule=BlockState::from_id(state)?.block().after_break_rule();
        Some(super::super::block_drops::mining_experience(self.shared.world.levels.get_mut(world)?,rule,&stack))
    }

    fn block(&mut self, index: usize, position: [i32; 3]) -> Option<calcite_plugins::BlockState> {
        let level=self.plugin_level_at(index,position)?;
        Some(describe_block(level.block(position)))
    }

    fn sign_editor(&mut self,index:usize,pos:[i32;3])->Option<u128>{
        self.plugin_level_at(index,pos)?.sign(pos)?.editor
    }

    fn set_sign_editor(&mut self,index:usize,pos:[i32;3],editor:Option<u128>)->bool{
        let Some(sign)=self.plugin_level_at(index,pos).and_then(|level|level.sign_mut(pos))else{return false;};
        sign.editor=editor;
        true
    }

    fn tile_data(&mut self,index:usize,pos:[i32;3],format:calcite_plugins::TileFormat)->Option<calcite_nbt::Compound>{
        let entity=self.plugin_level_at(index,pos)?.block_entity(pos)?;
        Some(match format{
            calcite_plugins::TileFormat::Full=>entity.save_with_full_metadata(),
            calcite_plugins::TileFormat::Components=>entity.save_without_metadata(),
            calcite_plugins::TileFormat::Custom=>entity.save_custom_only(),
        })
    }

    fn update_tile(&mut self,index:usize,pos:[i32;3],data:&calcite_nbt::Compound,custom:bool)->bool{
        self.plugin_level_at(index,pos).is_some()&&self.apply_tile_data(index,pos,data,custom)
    }

    fn notify_block(&mut self,index:usize,pos:[i32;3],previous:u16,neighbors:bool,network:bool,validate:bool){
        let Some(old)=BlockState::from_id(previous) else{return;};
        let Some(level)=self.plugin_level_at(index,pos) else{return;};
        let mut state=level.block(pos);
        if validate {
            let valid=level.update_from_neighbour_shapes_ticking(state,pos);
            if valid!=state{
                level.set_block(pos,valid,UPDATE_KNOWN_SHAPE);
                state=level.block(pos);
            }
        }
        if network {level.send_block_updated(pos);}
        if neighbors {
            level.update_neighbors_at(pos,old.block());
            if state.has_analog_output_signal(){
                level.update_neighbour_for_output_signal(pos,state.block());
            }
        }
    }

    fn set_block(&mut self, index: usize, position: [i32; 3], state:u16, physics: bool, nbt:Option<&[u8]>) -> bool {
        let Some(state)=BlockState::from_id(state) else{return false};
        let Some(level)=self.plugin_level_at(index,position) else{return false;};
        let flags=if physics { UPDATE_ALL } else { UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE };
        if let Some(bytes)=nbt {
            let Some(kind)=state.block_entity_type() else{return false;};
            let Ok(tag)=calcite_nbt::read_named(bytes,&mut calcite_nbt::Accounter::default_quota()) else{return false;};
            if let Some(id)=tag.get("id") && !matches!(id,calcite_nbt::Tag::String(name) if name==crate::world::block_entities::type_name(kind)){return false;}
            let input=super::super::commands::BlockInput{state,properties:Vec::new(),nbt:Some(tag)};
            return input.place(level,position,flags|UPDATE_KNOWN_SHAPE);
        }
        level.block(position) == state || level.set_block(position, state, flags)
    }

    fn send_block_change(&self,player:u128,location:Location,state:u16){
        let Some(id)=self.player_by_uuid(player) else{return};
        if self.player(id).is_none_or(|p|p.level_index()!=location.world){return;}
        let pos=location.position.map(|v|v.floor() as i32);
        if !self.shared.world.levels[location.world].is_in_world_bounds(pos){return;}
        send(&self.peers[&id].commands,play::block_update(play::pack_position(pos),i32::from(state)));
    }

    fn highest_block(&mut self, index: usize, x: i32, z: i32) -> Option<i32> {
        let level = self.shared.world.levels.get_mut(index)?;
        if !valid_chunk(x >> 4, z >> 4) { return None; }
        level.load_chunk((x >> 4, z >> 4));
        Some(level.height(HeightmapKind::MotionBlocking, x, z) - 1)
    }
}
