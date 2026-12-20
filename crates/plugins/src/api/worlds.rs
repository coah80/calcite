use super::{PLAYER, location::{LOCATION, VECTOR, BLOCK_VECTOR, CHUNK, BLOCK, CRAFT_BLOCK, illegal}};
mod chunks;
mod actions;
pub(super) mod spawner;
mod creator;
pub(super) use chunks::ChunkQueue;
use super::signs;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Location, Sender};

pub(super) const WORLD: &str = "org/bukkit/craftbukkit/CraftWorld";
pub(super) const LEVEL_DATA:&str="io/papermc/paper/world/saveddata/PaperLevelOverrides";
pub(super) const RESPAWN_DATA:&str="net/minecraft/world/level/storage/LevelData$RespawnData";
pub(super) const STRATEGY:&str="net/minecraft/world/level/chunk/Strategy";
pub(super) const PALETTES:&str="net/minecraft/world/level/chunk/PalettedContainerFactory";
pub(super) const LEVEL: &str = "net/minecraft/server/level/ServerLevel";
const WORLD_DATA: &str = "net/minecraft/world/level/storage/WorldData";
pub(super) const WORLD_API: &str = "org/bukkit/World";
pub(super) const BORDER: &str = "org/bukkit/WorldBorder";
const NATIVE_BORDER:&str="net/minecraft/world/level/border/WorldBorder";
pub(super) const SNAPSHOT:&str="org/bukkit/block/BlockState";
pub(super) const TILE:&str="org/bukkit/block/TileState";
pub(super) const BASE_SPAWNER: &str = "org/bukkit/spawner/BaseSpawner";
pub(super) const SPAWNER: &str = "org/bukkit/spawner/Spawner";
use super::inventory::containers::{CONTAINER,container_class,is_container,known_container};
const ENV: &str = "org/bukkit/World$Environment";

pub(super) fn assignable(name: &str, target: &str) -> bool {
    if name==CRAFT_BLOCK&&matches!(target,BLOCK|"org/bukkit/metadata/Metadatable"|"org/bukkit/Translatable"){return true;}
    if name==LEVEL&&matches!(target,ACCESSOR|"net/minecraft/world/level/BlockGetter"|"net/minecraft/world/level/LevelReader"|"net/minecraft/world/level/LevelWriter"){return true;}
    if signs::assignable(name,target){return true;}
    if name==spawner::SPAWNER && matches!(target,TILE|SNAPSHOT|BASE_SPAWNER|SPAWNER){return true;}
    if name==SPAWNER && target==BASE_SPAWNER{return true;}
    if target==SNAPSHOT{return name==TILE||is_container(name);}
    if target=="org/bukkit/block/Furnace"&&matches!(name,"org/bukkit/block/Smoker"|"org/bukkit/block/BlastFurnace"){return true;}
    if matches!(target,CONTAINER|TILE|"org/bukkit/inventory/InventoryHolder"|"org/bukkit/inventory/BlockInventoryHolder"){return is_container(name);}
    name == WORLD && target == WORLD_API ||
        matches!(name, WORLD | WORLD_API) && matches!(target, "org/bukkit/Keyed" | "org/bukkit/RegionAccessor" | "org/bukkit/generator/WorldInfo")
}

pub(super) const ACCESSOR:&str="net/minecraft/world/level/LevelAccessor";
pub(super) const FACE: &str = "org/bukkit/block/BlockFace";

fn tile_class(entity:crate::BlockEntity)->&'static str{
    if entity.container{CONTAINER}else{TILE}
}

pub(super) fn offset(face: &str) -> Option<[i32; 3]> {
    let mut pos = [0;3];
    for part in face.split('_') {
        match part {
            "WEST" => pos[0]-=1,
            "EAST" => pos[0]+=1,
            "DOWN" => pos[1]-=1,
            "UP" => pos[1]+=1,
            "NORTH" => pos[2]-=1,
            "SOUTH" => pos[2]+=1,
            "SELF" => (),
            _ => return None,
        }
    }
    Some(pos)
}

impl Execution<'_> {
    pub(super) fn entity_counter(&mut self)->Result<Value>{
        let counter=self.new_object("java/util/concurrent/atomic/AtomicInteger")?;
        self.put(counter,crate::java::ENTITY_COUNTER,true.into())?;
        self.put(counter,"value",Value::Int(0))?;
        Ok(counter)
    }

    pub(super) fn face(&mut self, delta:[i32;3])->Result<Value> {
        let names = super::enums::variants(FACE).unwrap_or_default();
        match names.iter().find(|name|offset(name)==Some(delta)) {
            Some(name)=> self.enum_value(FACE,name),
            None=> Ok(Value::Null),
        }
    }

    fn face_api(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>> {
        let delta=offset(self.text(this)?).ok_or_else(|| illegal("unknown block face"))?;
        let squared = delta.iter().map(|n|n*n).sum::<i32>();
        Ok(Some(match m.name {
            "getModX"=>Value::Int(delta[0]),
            "getModY"=>Value::Int(delta[1]),
            "getModZ"=>Value::Int(delta[2]),
            "isCartesian"=>(squared==1).into(),
            "getOppositeFace"=>self.face(delta.map(|n|-n))?,
            "getDirection"=> {
                let length = f64::from(squared.max(1)).sqrt();
                self.vector(delta.map(|n|f64::from(n)/length))?
            }
            _=>return Ok(None),
        }))
    }

    pub(crate) fn loaded_world_count(&self)->Result<usize>{
        Ok(self.server()?.world_count().min(self.vm.visible_worlds))
    }

    fn world_list(&mut self, value: fn(&mut Self, usize) -> Result<Value>) -> Result<Value> {
        let mut worlds = Vec::new();
        for index in 0..self.loaded_world_count()? {
            if self.server()?.world(index).is_some() { worlds.push(value(self, index)?); }
        }
        self.list(worlds)
    }

    pub(super) fn world_value(&mut self, index: usize) -> Result<Value> {
        let world = self.server()?.world(index).ok_or_else(|| illegal("unknown world"))?;
        let value = self.named(WORLD, &world.key)?;
        self.put(value, "index", Value::Int(index as i32))?;
        Ok(value)
    }

    pub(super) fn native_level(&mut self,index:usize)->Result<Value>{
        let world=self.server()?.world(index).ok_or_else(||illegal("world unloaded"))?;
        let level=self.named(LEVEL,&world.key)?;
        self.put(level,"index",Value::Int(index as i32))?;
        let data=self.named(LEVEL_DATA,&world.key)?;
        self.put(data,"index",Value::Int(index as i32))?;
        self.put(level,&format!("{LEVEL}.serverLevelData"),data)?;
        Ok(level)
    }

    pub(super) fn find_world(&mut self, lookup:Value)->Result<Value>{
        let game=self.server()?;
        let result=(0..self.loaded_world_count()?).find(|&index| game.world(index).is_some_and(|world|{
            self.id(lookup).ok()==Some(world.uid)||self.text(lookup).is_ok_and(|v|world.name.eq_ignore_ascii_case(v)||world.key==v)
        }));
        if let Some(index)=result {self.world_value(index)}else{Ok(Value::Null)}
    }

    pub(super) fn entity_location(&mut self, player: Value) -> Result<Location> {
        if !self.field(player,"disconnected").truth()&&let Some(loc)=self.server()?.location(self.id(player)?){return Ok(loc);}
        let spawn=self.field(player,"sessionLocation");
        if spawn!=Value::Null{self.location(spawn)}else{Err(illegal("entity unavailable"))}
    }

    fn world_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        if matches!(m.name,"getViewDistance"|"getSimulationDistance"){return self.settings_api(m);}
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        let index = self.level_index(this)?;
        let world = self.server()?.world(index).ok_or_else(|| illegal("world unloaded"))?;
        let result = match m.name {
            "strikeLightning"|"strikeLightningEffect"|"createExplosion"=>self.world_action(index,m,args)?,
            "getHandle" => self.native_level(index)?,
            "save"=>{self.request_world_save(index,this)?;Null}
            "getGameRules"|"isGameRule"|"getGameRuleValue"|"getGameRuleDefault"|"setGameRule"|"setGameRuleValue"=>return self.rule_api(m,this,args),
            "getKey" | "key" => self.key(&world.key)?,
            "getName" => self.string(world.name)?,
            "getUID" => self.uuid(world.uid)?,
            "getWorldFolder" => self.allocate("java/io/File", Data::Text(world.folder.to_string_lossy().into_owned()))?,
            "getWorldPath" => self.allocate("java/nio/file/Path", Data::Text(world.folder.to_string_lossy().into_owned()))?,
            "getSeed" => Long(world.seed),
            "getTime" => Long(world.time.rem_euclid(24_000)),
            "getFullTime" => Long(world.time),
            "setTime" | "setFullTime"=>{
                let ticks=first()?.long()?;
                let total=if m.name=="setFullTime"{ticks}else{
                    let delta=ticks.rem_euclid(24_000)-world.time.rem_euclid(24_000);
                    world.time.wrapping_add(delta.rem_euclid(24_000))
                };
                if !self.server_mut()?.set_time(index,total){return Err(illegal("world has no default clock"));}
                Null
            }
            "getGameTime" => Long(world.game_time),
            "getDifficulty" => self.enum_at("org/bukkit/Difficulty",i32::from(world.difficulty))?,
            "setDifficulty"=>{
                let difficulty=self.field(first()?,"ordinal").int()?;
                if !(0..=3).contains(&difficulty){return Err(illegal("invalid world difficulty"));}
                self.server_mut()?.set_difficulty(difficulty as u8);
                Null
            }
            "isHardcore" => world.hardcore.into(),
            "getWorldType"=>self.enum_value("org/bukkit/WorldType",match world.noise_settings{
                _ if world.flat=>"FLAT",
                Some("minecraft:large_biomes")=>"LARGE_BIOMES",
                Some("minecraft:amplified")=>"AMPLIFIED",
                _=>"NORMAL",
            })?,
            "getGenerator"|"getBiomeProvider"=>Null,
            "canGenerateStructures"=>world.generates_structures.into(),
            "getEnvironment" => self.enum_value(ENV, match world.key.as_str() {
                "minecraft:overworld" => "NORMAL",
                "minecraft:the_nether" => "NETHER",
                "minecraft:the_end" => "THE_END",
                _ => "CUSTOM",
            })?,
            "getPVP" => world.pvp.into(),
            "setPVP"=>{self.server_mut()?.change_rule("pvp",first()?.int()?);Null}
            "setSpawnFlags"=>{
                self.put(this,"allowMonsters",first()?)?;
                self.put(this,"allowAnimals",arg(args,1)?)?;
                Null
            }
            "getAllowMonsters"|"getAllowAnimals"=>{
                let flag=self.field(this,if m.name=="getAllowMonsters"{"allowMonsters"}else{"allowAnimals"});
                (flag==Null||flag.truth()).into()
            }
            "getPluginChunkTickets" if args.is_empty()=>{
                let tickets=self.field(this,"pluginTickets");
                let held=if tickets==Null{Vec::new()}else{self.vm.heap.values(tickets)?.into_owned()};
                let mut grouped:Vec<(Value,Vec<Value>)>=Vec::new();
                for entry in held.chunks(3){
                    let chunk=self.chunk_object(this,entry[1].int()?,entry[2].int()?)?;
                    match grouped.iter_mut().find(|(plugin,_)|*plugin==entry[0]){
                        Some((_,chunks))=>chunks.push(chunk),
                        None=>grouped.push((entry[0],vec![chunk])),
                    }
                }
                let mut entries=Vec::with_capacity(grouped.len());
                for (plugin,chunks) in grouped{entries.push((plugin,self.list(chunks)?));}
                self.allocate("java/util/HashMap",Data::Map(entries))?
            }
            "addPluginChunkTicket"|"removePluginChunkTicket"|"removePluginChunkTickets"|"getPluginChunkTickets" if !args.is_empty()=>{
                let tickets=match self.field(this,"pluginTickets"){
                    Null=>{
                        let created=self.allocate("[Ljava/lang/Object;",Data::Values(Vec::new()))?;
                        self.put(this,"pluginTickets",created)?;
                        created
                    }
                    existing=>existing,
                };
                let held=self.vm.heap.values(tickets)?.into_owned();
                let owner=first()?;
                let (x,z)=if args.len()>=2{(first()?.int()?,arg(args,1)?.int()?)}else{(0,0)};
                let owner=if args.len()==3{arg(args,2)?}else{owner};
                let at=|entry:&[Value]|entry[1]==Int(x)&&entry[2]==Int(z);
                let kept=|keep:&dyn Fn(&[Value])->bool|held.chunks(3).filter(|entry|keep(entry)).flatten().copied().collect::<Vec<_>>();
                let (remaining,result)=match m.name{
                    "getPluginChunkTickets"=>{
                        let plugins=held.chunks(3).filter(|entry|at(entry)).map(|entry|entry[0]).collect();
                        return self.list(plugins).map(Some);
                    }
                    "addPluginChunkTicket" if held.chunks(3).any(|entry|entry[0]==owner&&at(entry))=>(held.clone(),false.into()),
                    "addPluginChunkTicket"=>{
                        self.charge(32_768)?;
                        if !self.server_mut()?.load_chunk(index,x,z,true){return Ok(Some(false.into()));}
                        let mut added=held.clone();
                        added.extend([owner,Int(x),Int(z)]);
                        (added,true.into())
                    }
                    "removePluginChunkTicket"=>{
                        let remaining=kept(&|entry|!(entry[0]==owner&&at(entry)));
                        let removed=remaining.len()!=held.len();
                        (remaining,removed.into())
                    }
                    _=>(kept(&|entry|entry[0]!=owner),Null),
                };
                *self.vm.heap.values_mut(tickets)?=remaining;
                result
            }
            "getKeepSpawnInMemory"=>false.into(),
            "setKeepSpawnInMemory"=>Null,
            "isAutoSave"=>(!self.field(this,"autoSaveDisabled").truth()).into(),
            "setAutoSave"=>{self.put(this,"autoSaveDisabled",(!first()?.truth()).into())?;Null}
            "getPopulators"=>match self.field(this,"populators"){
                Null=>{let list=self.list(Vec::new())?;self.put(this,"populators",list)?;list}
                list=>list,
            },
            "getClearWeatherDuration"=>Int(world.weather.clear_ticks),
            "getWeatherDuration"=>Int(world.weather.rain_ticks),
            "getThunderDuration"=>Int(world.weather.thunder_ticks),
            "isClearWeather"=>(!world.weather.raining&&!world.weather.thundering).into(),
            "hasStorm"=>world.weather.raining.into(),
            "isThundering"=>world.weather.thundering.into(),
            "setStorm"|"setThundering"|"setWeatherDuration"|"setThunderDuration"|"setClearWeatherDuration"=>{
                let mut weather=world.weather;
                match m.name{
                    "setStorm"=>{weather.raining=first()?.truth();weather.clear_ticks=0;weather.rain_ticks=0;}
                    "setThundering"=>{weather.thundering=first()?.truth();weather.clear_ticks=0;weather.thunder_ticks=0;}
                    "setWeatherDuration"=>weather.rain_ticks=first()?.int()?,
                    "setThunderDuration"=>weather.thunder_ticks=first()?.int()?,
                    _=>weather.clear_ticks=first()?.int()?,
                }
                if self.cancel_plugin_weather(index,world.weather,weather)?{return Ok(Some(Null));}
                self.server_mut()?.set_weather(weather);
                Null
            }
            "getMinHeight" => Int(world.min_y),
            "getMaxHeight" => Int(world.min_y + world.height),
            "getLogicalHeight" => Int(world.logical_height),
            "getSeaLevel" => Int(world.sea_level),
            "getSpawnLocation" => self.location_object(world.spawn, None)?,
            "setSpawnLocation"=>{
                let location=if args.len()==1{self.location(first()?)?}else{
                    Location{world:index,position:self.position_from(args)?.map(f64::from),
                        rotation:[args.get(3).copied().map(|yaw|yaw.float()).transpose()?.unwrap_or_default(),0.0]}
                };
                (location.world==index&&self.server_mut()?.set_world_spawn(location)).into()
            }
            "getPlayerCount" | "getPlayers" | "players" => {
                let game = self.server()?;
                let ids = game.online().into_iter().filter(|&id| game.location(id).is_some_and(|p| p.world == index)).collect::<Vec<_>>();
                if m.name == "getPlayerCount" { Int(ids.len() as i32) } else {
                    let players = ids.into_iter().map(|id| {
                        let player=self.sender(Sender::Player(id))?;
                        if m.name=="players"{self.native_player(player)}else{Ok(player)}
                    }).collect::<Result<_>>()?;
                    self.list(players)?
                }
            }
            "getWorldBorder" => {
                let value = self.named(BORDER, &world.key)?;
                self.put(value, "world", this)?;
                value
            }
            "getBlockAt" | "getType" => {
                let pos = self.position_from(args)?;
                if m.name == "getType" { self.block_type(index, pos)? }
                else { self.block_object(this, pos)? }
            }
            "getHighestBlockYAt" | "getHighestBlockAt" => {
                let (x,z) = if let Int(x) = first()? { (x,arg(args,1)?.int()?) } else {
                    let [x,_,z] = self.position_from(&args[..1])?;
                    (x,z)
                };
                self.charge(4096)?;
                let y = self.server_mut()?.highest_block(index,x,z).ok_or_else(|| illegal("invalid coordinates"))?;
                if m.name == "getHighestBlockAt" { self.block_object(this,[x,y,z])? } else { Int(y) }
            }
            "generateTree"=>{
                let pos=self.position_from(&args[..1])?;
                let tree=self.text(arg(args,1)?)?.to_owned();
                self.charge(32768)?;
                self.server_mut()?.generate_tree(index,pos,&tree).into()
            }
            "getForceLoadedChunks"=>{
                let chunks=self.server()?.forced_chunks(index).into_iter()
                    .map(|(x,z)|self.chunk_object(this,x,z)).collect::<Result<_>>()?;
                self.list(chunks)?
            }
            "isChunkForceLoaded"|"setChunkForceLoaded"|"unloadChunk"|"unloadChunkRequest"=>{
                let (pos,options)=if let Int(x)=first()? {((x,arg(args,1)?.int()?),&args[2..])}else{
                    ((self.field(first()?,"x").int()?,self.field(first()?,"z").int()?),&args[1..])
                };
                match m.name {
                    "isChunkForceLoaded"=>self.server()?.is_forced(index,pos).into(),
                    "setChunkForceLoaded"=>{self.server_mut()?.force_chunk(index,pos,arg(options,0)?.truth());Null}
                    _=>self.server_mut()?.unload_chunk(index,pos,options.first().is_none_or(|v|v.truth()),m.name=="unloadChunkRequest").into(),
                }
            }
            "getLoadedChunks" | "getChunkCount" => {
                let list = self.server()?.loaded_chunks(index);
                if m.name == "getChunkCount" { Int(list.len() as i32) } else {
                    let values = list.into_iter().map(|(x,z)| self.chunk_object(this,x,z)).collect::<Result<_>>()?;
                    self.allocate("[Lorg/bukkit/Chunk;", Data::Values(values))?
                }
            }
            "isChunkGenerated" => {
                self.charge(2048)?;
                self.server()?.generated_chunk(index, first()?.int()?, arg(args,1)?.int()?).into()
            }
            "isChunkGeneratedAsync" => {
                let pos=(first()?.int()?,arg(args,1)?.int()?);
                self.request_chunk(this,index,pos,chunks::Operation::Generated,false,Null)?
            }
            "isChunkLoaded" | "getChunkAt" | "getChunkAtAsync" | "getChunkAtAsyncUrgently" | "loadChunk" => {
                let (x,z,generate) = if let Int(x) = first()? {
                    (x, arg(args,1)?.int()?, args.get(2).is_none_or(|v| v.truth()))
                } else if self.vm.heap.class(first()?)? == CHUNK {
                    (self.field(first()?, "x").int()?, self.field(first()?, "z").int()?, true)
                } else {
                    let [x,_,z] = self.position_from(&args[..1])?;
                    (x >> 4, z >> 4, args.get(1).is_none_or(|v| v.truth()))
                };
                if m.name.contains("Async") {
                    let callback = if m.result() == "V" { *args.last().ok_or_else(|| Fault::missing(&m))? } else { Null };
                    let urgent_index=if matches!(first()?,Int(_)){3}else{2};
                    let urgent = m.name.ends_with("Urgently") || matches!(args.get(urgent_index), Some(Int(1)));
                    self.request_chunk(this, index, (x,z), chunks::Operation::Load{generate}, urgent, callback)?
                } else if m.name == "isChunkLoaded" { self.server()?.has_chunk(index,x,z).into() } else {
                    self.charge(32_768)?;
                    let loaded = self.server_mut()?.load_chunk(index, x, z, generate);
                    if m.name == "loadChunk" {
                        if m.result() == "V" { Null } else { loaded.into() }
                    } else {
                        if loaded { self.chunk_object(this,x,z)? } else { Null }
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn visible_block(&mut self,level:usize,pos:[i32;3])->Result<Option<crate::BlockState>>{
        if let Some(placement)=&self.vm.bindings.placement && placement.world==level{
            if placement.pos==pos{return Ok(Some(placement.block.clone()));}
            if let Some((at,data))=&placement.partner && *at==pos{return Ok(Some(data.clone()));}
        }
        Ok(self.server_mut()?.block(level,pos))
    }

    fn block_type(&mut self, index: usize, pos: [i32; 3]) -> Result<Value> {
        self.charge(512)?;
        let kind = self.visible_block(index,pos)?.map_or("minecraft:air",|state|state.kind);
        self.material(kind)
    }

    pub(super) fn snapshot(&mut self,block:Value,class:&str)->Result<Value>{
        let index=self.level_index(self.field(block,"world"))?;
        let pos=self.position_from(&[block])?;
        let class=if class==SNAPSHOT{self.server_mut()?.block_entity(index,pos).map_or(SNAPSHOT,tile_class)}else{class};
        let state=self.visible_block(index,pos)?.ok_or_else(||illegal("invalid block location"))?;
        let class=if state.kind==spawner::BLOCK {spawner::SPAWNER}
            else if class==CONTAINER{container_class(state.kind)}else if class==TILE{signs::sign_class(state.kind).unwrap_or(class)}else{class};
        let snapshot=self.copy_object(block,class)?;
        if signs::is_sign(class){self.capture_sign(snapshot,index,pos)?;}
        if class==spawner::SPAWNER {
            let data=self.server_mut()?.tile_data(index,pos,crate::TileFormat::Custom).ok_or_else(||illegal("missing spawner"))?;
            self.read_spawner(snapshot,&data)?;
        }
        if class!=SNAPSHOT {self.capture_tile_values(snapshot,index,pos)?;}
        if is_container(class){self.capture_inventory(snapshot)?;}
        let data=self.block_data(state)?;
        self.put(snapshot,"snapshot",data)?;
        Ok(snapshot)
    }

    pub(super) fn unplaced_snapshot(&mut self,data:Value)->Result<Value>{
        let state=calcite_data::BlockState::from_id(self.state_id(data)?).ok_or_else(||illegal("invalid block state"))?;
        let kind=state.block().name();
        let class=if kind==spawner::BLOCK {spawner::SPAWNER}
            else if !state.has_block_entity(){SNAPSHOT}
            else{signs::sign_class(kind).or_else(||known_container(kind)).unwrap_or(TILE)};
        let snapshot=self.new_object(class)?;
        if class==spawner::SPAWNER { self.read_spawner(snapshot,&calcite_nbt::Compound::new())?; }
        self.set_coordinates(snapshot,[0.;3])?;
        let copy=self.copy_object(data,&self.vm.heap.class(data)?.to_owned())?;
        self.put(snapshot,"snapshot",copy)?;
        Ok(snapshot)
    }

    fn snapshot_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let block=self.field(this,"snapshot");
        let value=match m.name{
            "getType"=>{
                let state=self.resolve_block(self.text(block)?)?;
                self.material(state.kind)?
            }
            "getBlockData" | "getData"=>self.copy_object(block,&self.vm.heap.class(block)?.to_owned())?,
            "setBlockData"|"setData"|"setType"=>{
                let input=arg(args,0)?;
                let state=if m.name=="setType"{self.resolve_block(&super::inventory::material_id(self.text(input)?))?}
                    else{self.resolve_block(self.text(input)?)?};
                let data=self.block_data(state)?;
                self.put(this,"snapshot",data)?;
                Value::Null
            }
            "getBlock"|"getWorld" if self.field(this,"world")==Value::Null=>return Err(illegal("block state is not placed")),
            "getBlock"=>self.block_object(self.field(this,"world"),self.position_from(&[this])?)?,
            "getInventory"|"getBlockInventory"|"getSnapshotInventory" if is_container(self.vm.heap.class(this)?)=>self.block_inventory(this,m.name)?,
            "getPersistentDataContainer" if self.field(this,"persistentValues")!=Value::Null=>self.field(this,"persistentValues"),
            "isPlaced"=>(self.field(this,"world")!=Value::Null).into(),
            "update" if self.field(this,"world")==Value::Null=>true.into(),
            "update"=>{
                let level=self.level_index(self.field(this,"world"))?;
                let pos=self.position_from(&[this])?;
                let state=self.resolve_block(self.text(block)?)?;
                let allowed=args.first().is_some_and(|v|v.truth())||self.server_mut()?.block(level,pos).is_some_and(|b|b.kind==state.kind);
                let same=self.server_mut()?.block(level,pos).is_some_and(|b|b.id==state.id);
                (allowed&&(same||self.server_mut()?.set_block(level,pos,state.id,args.get(1).is_none_or(|v|v.truth()),None))&&self.apply_inventory(this)?&&self.apply_sign(this,level,pos)?&&self.apply_spawner(this,level,pos)?&&self.apply_tile_values(this,level,pos)?).into()
            }
            _=>return self.location_api(m,this,args)
        };
        Ok(Some(value))
    }

    fn block_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let world = self.field(this, "world");
        let index = self.level_index(world)?;
        let pos = self.position_from(&[this])?;
        let result = match m.name {
            "getTranslationKey"|"translationKey"=>{
                let state=self.visible_block(index,pos)?.ok_or_else(||illegal("invalid block position"))?;
                self.string(crate::items::translation_key(state.kind,true))?
            }
            "getType" => self.block_type(index, pos)?,
            "getNMS" if m.class==CRAFT_BLOCK => self.native_state_at(index, pos)?,
            "getLevel"=>self.native_level(index)?,
            "getCraftWorld"=>world,
            "getBlockSoundGroup"=>{
                let state=self.visible_block(index,pos)?.ok_or_else(||illegal("invalid block position"))?;
                self.sound_group(state.id)?
            }
            "breakNaturally" => {
                self.charge(2048)?;
                let (tool, flags) = if m.arguments().next() == Some("Lorg/bukkit/inventory/ItemStack;") {
                    let tool = arg(args, 0)?;
                    let stack = if tool == Value::Null { None } else {
                        let item = self.item_data(tool)?;
                        Some(if item.is_empty() { calcite_items::ItemStack::new(0, 0, Default::default()) }
                            else { item.stack().ok_or_else(|| illegal("invalid tool"))? })
                    };
                    (stack, &args[1..])
                } else { (None, args) };
                let options = crate::BreakOptions {
                    effect: flags.first().is_some_and(|v| v.truth()),
                    experience: flags.get(1).is_some_and(|v| v.truth()),
                    force_effect: flags.get(2).is_some_and(|v| v.truth()),
                };
                self.server_mut()?.break_naturally(index, pos, tool.as_ref(), options).into()
            }
            "getDrops"=>{
                self.charge(2048)?;
                let tool=match args.first(){
                    None|Some(Value::Null)=>crate::Item::empty(),
                    Some(&item)=>self.item_data(item)?.clone(),
                };
                let breaker=args.get(1).filter(|v|**v!=Value::Null).map(|&v|self.id(v)).transpose()?;
                let drops=self.server_mut()?.block_loot(index,pos,&tool,breaker).ok_or_else(||illegal("could not calculate block drops"))?;
                let items=drops.into_iter().map(|item|self.item_value(item)).collect::<Result<_>>()?;
                self.list(items)?
            }
            "getPosition"=>self.native_block_pos(pos)?,
            "getState"=>self.snapshot(this,SNAPSHOT)?,
            "getLightFromBlocks"|"getLightFromSky"|"getLightLevel"=>{
                let values=self.server_mut()?.block_light(index,pos).ok_or_else(||illegal("block outside world bounds"))?;
                Value::Int(values[match m.name{"getLightFromBlocks"=>0,"getLightFromSky"=>1,_=>2}])
            }
            "isPassable"|"getBoundingBox"|"getCollisionShape"=>{
                let boxes=self.server_mut()?.block_shape(index,pos,m.name!="getBoundingBox")
                    .ok_or_else(||illegal("block outside world bounds"))?;
                match m.name{
                    "isPassable"=>boxes.is_empty().into(),
                    "getBoundingBox"=>{
                        let bounds=boxes.first().copied().unwrap_or_else(||crate::Aabb::new([0.;3],[0.;3]));
                        self.bounding_box(bounds.moved_to_block(pos))?
                    }
                    _=>self.voxel_shape(boxes)?,
                }
            }
            "isEmpty" | "isLiquid" => {
                let value = self.block_type(index, pos)?;
                let kind = self.text(value)?;
                if m.name == "isEmpty" { matches!(kind, "AIR" | "CAVE_AIR" | "VOID_AIR").into() }
                else { matches!(kind, "WATER" | "LAVA").into() }
            }
            "getBlockData"=>{
                self.charge(512)?;
                let state=self.visible_block(index,pos)?.ok_or_else(||illegal("invalid block position"))?;
                self.block_data(state)?
            }
            "setType"|"setBlockData" => {
                let state=self.state_id(arg(args,0)?)?;
                let physics = args.get(1).is_none_or(|v| v.truth());
                self.charge(2048)?;
                if !self.server_mut()?.set_block(index, pos, state, physics, None) { return Err(illegal("invalid block or position")); }
                Value::Null
            }
            "getFace" => {
                let other = arg(args,0)?;
                let target = self.position_from(&[other])?;
                if self.field(other,"world")==world {
                    self.face([0,1,2].map(|i|target[i].saturating_sub(pos[i])))?
                } else {Value::Null}
            }
            "getRelative" => {
                let delta = if args.len() == 3 { self.position_from(args)? } else {
                    let distance = args.get(1).copied().unwrap_or(Value::Int(1)).int()?;
                    let unit = offset(self.text(arg(args,0)?)?).ok_or_else(|| illegal("unknown block face"))?;
                    unit.map(|n| n.wrapping_mul(distance))
                };
                self.block_object(world, [0,1,2].map(|i| pos[i].wrapping_add(delta[i])))?
            }
            _ => return self.location_api(m,this,args),
        };
        Ok(Some(result))
    }

    fn chunk_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let world = self.field(this, "world");
        let index = self.level_index(world)?;
        let x = self.field(this, "x").int()?;
        let z = self.field(this, "z").int()?;
        let result = match m.name {
            "getPersistentDataContainer"=>self.holder_data_view(this)?,
            "getChunkSnapshot"=>self.chunk_snapshot(index,x,z,args)?,
            "getEntities"=>{
                let ids=self.server()?.entities(index);
                self.charge(ids.len())?;
                let mut entries=Vec::new();
                for id in ids {
                    if let Some(loc)=self.server()?.location(id)
                        && (loc.position[0].floor() as i32 >> 4)==x
                        && (loc.position[2].floor() as i32 >> 4)==z {
                        let entity=self.entity_value(id)?;
                        if entity!=Value::Null {entries.push(entity);}
                    }
                }
                self.allocate(m.result(),Data::Values(entries))?
            }
            "getTileEntities"=>{
                self.charge(8192)?;
                let tiles=self.server_mut()?.block_entities(index,x,z);
                let mut entries=Vec::new();
                for tile in tiles{
                    self.charge(256)?;
                    let block=self.block_object(world,tile.position)?;
                    entries.push(self.snapshot(block,tile_class(tile))?);
                }
                self.allocate(m.result(),Data::Values(entries))?
            }
            "getLoadLevel" => {
                let level = self.server()?.chunk_load_level(index, x, z);
                self.enum_value("org/bukkit/Chunk$LoadLevel", level)?
            }
            "isForceLoaded"=>self.server()?.is_forced(index,(x,z)).into(),
            "setForceLoaded"=>{self.server_mut()?.force_chunk(index,(x,z),arg(args,0)?.truth());Value::Null}
            "unload"=>self.server_mut()?.unload_chunk(index,(x,z),args.first().is_none_or(|v|v.truth()),false).into(),
            "isLoaded" | "isEntitiesLoaded" => self.server()?.has_chunk(index, x, z).into(),
            "load" => {
                self.charge(32_768)?;
                self.server_mut()?.load_chunk(index, x, z, args.first().is_none_or(|v| v.truth())).into()
            }
            "getBlock" => {
                let [dx, y, dz] = self.position_from(args)?;
                self.block_object(world, [x << 4 | (dx & 15), y, z << 4 | (dz & 15)])?
            }
            "getChunkKey" => Value::Long((i64::from(z) << 32) | i64::from(x as u32)),
            _ => return self.location_api(m,this,args),
        };
        Ok(Some(result))
    }

    fn border(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Double,Int};
        let world = self.field(this,"world");
        let index = if world==Value::Null{0}else{self.level_index(world)?};
        let border = self.border_values(this)?;
        if m.name.starts_with("set") || m.name == "changeSize" {return self.border_set(this,border,m,args);}
        let [x,z] = border.center;
        let result = match m.name {
            "getWorld" => world,
            "getCenter" => {
                let center=self.location_object(Location { world: index, position: [x,0.,z], rotation:[0.,0.] },None)?;
                if world==Value::Null{self.put(center,"world",Value::Null)?;}
                center
            }
            "getCenterX"=>Double(x),
            "getCenterZ"=>Double(z),
            "getMinX"|"getMaxX"|"getMinZ"|"getMaxZ"=>{
                let center=if m.name.ends_with('X'){x}else{z};
                let half=if m.name.starts_with("getMin"){-border.size/2.}else{border.size/2.};
                Double((center+half).clamp(-29_999_984.,29_999_984.))
            }
            "getSize" => Double(border.size),
            "getDamageAmount" => Double(border.damage),
            "getDamageBuffer" => Double(border.buffer),
            "getWarningDistance" => Int(border.warning_distance),
            "getWarningTime" if m.class != NATIVE_BORDER => Int(border.warning_time / 20),
            "getWarningTime" | "getWarningTimeTicks" => Int(border.warning_time),
            "getMaxSize" => Double(59_999_968.),
            "getMaxCenterCoordinate" => Double(29_999_984.),
            "isVirtual" => (world == Value::Null).into(),
            "isInside" => {
                let p = self.location(arg(args,0)?)?;
                ((world==Value::Null||p.world == index) && (p.position[0]-x).abs() < border.size/2. && (p.position[2]-z).abs() < border.size/2.).into()
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn worlds(&mut self, m: Member<'_>, this: Value, args: &[Value], server: bool) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let class = self.vm.heap.class(this).unwrap_or(m.class);
        let class = if matches!(m.class,LOCATION|VECTOR|BLOCK_VECTOR){m.class}else if self.is_entity_class(class) { PLAYER } else { class };
        let result = match (class,m.name) {
            (_,"createWorldBorder") if server=>self.new_object(BORDER)?,
            (PLAYER,"getWorldBorder"|"setWorldBorder")=>self.personal_border(this,args)?,
            (super::MINECRAFT_SERVER,"getServerDirectory")=>{
                self.allocate("java/nio/file/Path",Data::Text(std::env::current_dir()?.to_string_lossy().into_owned()))?
            }
            (_,"getWorldContainer"|"getLevelDirectory") if server=>{
                let server=self.server()?;
                let container=if m.name=="getWorldContainer"{server.world_directory().parent().map(std::path::Path::to_owned)}
                    else{server.world(0).and_then(|world|world.folder.parent().map(std::path::Path::to_owned))}.unwrap_or_default();
                let folder=std::path::absolute(if container.as_os_str().is_empty(){std::path::Path::new(".")}else{&container})?;
                let kind=if m.name=="getLevelDirectory"{"java/nio/file/Path"}else{"java/io/File"};
                self.allocate(kind,Data::Text(folder.to_string_lossy().into_owned()))?
            }
            (_, "getWorlds") if server => self.world_list(Self::world_value)?,
            (super::MINECRAFT_SERVER, "getAllLevels") => self.world_list(Self::native_level)?,
            (super::MINECRAFT_SERVER, "getWorldData") => self.named(WORLD_DATA, "Calcite")?,
            (WORLD_DATA, "enabledFeatures") => {
                let flags = self.server()?.feature_flags(false);
                self.feature_set(&flags)?
            }
            (_, "getWorld") if server => self.find_world(first()?)?,
            (_, "createWorld") if server => self.create_world(first()?)?,
            (_, "unloadWorld") if server => self.unload_world(first()?, arg(args, 1)?.truth())?.into(),
            (creator::CREATOR, _) => return self.world_creator(m, this, args),
            (_, "isOwnedByCurrentRegion" | "isGlobalTickThread") if server => self.active_worker().is_none().into(),
            (PLAYER, "getX" | "getY" | "getZ" | "getYaw" | "getPitch") => {
                let location = self.entity_location(this)?;
                match m.name {
                    "getYaw" => Value::Float(location.rotation[0]),
                    "getPitch" => Value::Float(location.rotation[1]),
                    "getX" => Value::Double(location.position[0]),
                    "getY" => Value::Double(location.position[1]),
                    _ => Value::Double(location.position[2]),
                }
            }
            (PLAYER, "getWorld"|"getLocation") => {
                let location=self.entity_location(this)?;
                if m.name=="getWorld"{self.world_value(location.world)?}else{self.location_object(location,args.first().copied())?}
            }
            (PLAYER, "teleport" | "teleportAsync") => {
                let dest = first()?;
                let loc = if self.is_instance(dest,LOCATION)? { self.location(dest)? } else { self.entity_location(dest)? };
                let id = self.id(this)?;
                let moved = self.teleport_bukkit_entity(id,loc,&args[1..])?;
                if m.name == "teleport" { moved.into() } else {
                    let done = self.boxed("java/lang/Boolean",moved.into())?;
                    self.completed_future(done)?
                }
            }
            (LEVEL, "players")=>return self.world_api(m,this,args),
            (LEVEL,"getLevelData")=>{
                let level=self.native_level(self.level_index(this)?)?;
                self.field(level,&format!("{LEVEL}.serverLevelData"))
            }
            (LEVEL_DATA,"getRespawnData")=>{
                let index=self.field(this,"index").int()? as usize;
                let world=self.server()?.world(index).ok_or_else(||illegal("world unloaded"))?;
                let position=self.native_block_pos(world.spawn.position.map(|v|v.floor() as i32))?;
                let data=self.new_object(RESPAWN_DATA)?;
                self.put(data,"pos",position)?;
                self.put(data,"yaw",Value::Float(world.spawn.rotation[0]))?;
                self.put(data,"pitch",Value::Float(world.spawn.rotation[1]))?;
                data
            }
            (RESPAWN_DATA,"pos"|"yaw"|"pitch")=>self.field(this,m.name),
            (LEVEL,"getWorldBorder")=>{
                let border=self.named(NATIVE_BORDER,&self.text(this)?.to_owned())?;
                self.put(border,"world",this)?;
                border
            }
            (LEVEL,"registryAccess")=>self.named(super::registry::game::FROZEN,"server")?,
            (LEVEL,"palettedContainerFactory")=>self.named(PALETTES,"server")?,
            (PALETTES,"defaultBlockState")=>self.native_state(calcite_data::Block::from_name("minecraft:air").ok_or_else(||illegal("missing air"))?.default_state())?,
            (PALETTES,"blockStatesStrategy"|"biomeStrategy")=>self.named(STRATEGY,m.name)?,
            (STRATEGY,"entryCount")=>Value::Int(if self.text(this)?=="biomeStrategy"{64}else{4096}),
            (PALETTES,"defaultBiome")=>{
                let biome=self.named(super::registry::game::BIOME,"minecraft:plains")?;
                self.named_holder("minecraft:worldgen/biome","minecraft:plains",biome)?
            }
            (LEVEL,"getFreeMapId")=>{
                let index=self.named(super::maps::INDEX,"server")?;
                self.next_map_id(index)?
            }
            (LEVEL,"getMapData")=>{
                let view=self.map_view_value(self.field(first()?,"id").int()?)?;
                self.world_map(view)?
            }
            (LEVEL,"setMapData")=>{self.set_level_map(this,first()?,arg(args,1)?)?;Value::Null}
            (LEVEL,"dimension")=>self.resource_key("minecraft:dimension",&self.text(this)?.to_owned())?,
            (LEVEL, "getWorld") => self.world_value(self.level_index(this)?)?,
            (LEVEL, "getServer") => self.named(super::MINECRAFT_SERVER, "Calcite")?,
            (LEVEL, "getSeed" | "getDayTime" | "getGameTime" | "getMinY" | "getMaxY") => {
                let level = self.server()?.world(self.level_index(this)?).ok_or_else(|| illegal("world unloaded"))?;
                match m.name {
                    "getSeed" => Value::Long(level.seed),
                    "getDayTime" => Value::Long(level.time),
                    "getGameTime" => Value::Long(level.game_time),
                    "getMinY" => Value::Int(level.min_y),
                    _ => Value::Int(level.min_y+level.height-1),
                }
            }
            (WORLD,"getPersistentDataContainer")=>self.holder_data_view(this)?,
            (WORLD,_) => return self.world_api(m,this,args),
            (LOCATION | VECTOR | BLOCK_VECTOR,_) => return self.location_api(m,this,args),
            (signs::SIGN_SIDE,_)=>return self.sign_api(m,this,args),
            (spawner::SPAWNER,_)=>return self.spawner_api(m,this,args),
            (class,_) if signs::is_sign(class)=>{
                if let Some(value)=self.sign_api(m,this,args)?{return Ok(Some(value));}
                return self.snapshot_api(m,this,args)
            }
            (class,_) if matches!(class,SNAPSHOT|TILE)||is_container(class)=>return self.snapshot_api(m,this,args),
            (FACE,_) if this!=Value::Null => return self.face_api(m,this),
            (BLOCK|CRAFT_BLOCK,_) => return self.block_api(m,this,args),
            (CHUNK,_) => return self.chunk_api(m,this,args),
            (super::snapshot::CHUNK_SNAPSHOT,_) => return self.chunk_snapshot_api(m,this,args),
            (BORDER|NATIVE_BORDER,_) => return self.border(m,this,args),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
