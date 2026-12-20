pub(super) mod particles;
use super::{PLAYER, worlds::WORLD};
use crate::Sound;
use crate::java::arg;
use crate::vm::{ Execution, Fault, Member, Result, Value};

pub(super) const STOP:&str="net/kyori/adventure/sound/SoundStop";
pub(super) const SOUND_GROUP:&str="org/bukkit/SoundGroup";
pub(super) const EMITTER:&str="net/kyori/adventure/sound/Sound$Emitter";
pub(super) const SOUND_BUILDER:&str="net/kyori/adventure/sound/Sound$Builder";
pub(super) const ADVENTURE_SOUND:&str="net/kyori/adventure/sound/Sound";
pub(super) const ADVENTURE_SOURCE:&str="net/kyori/adventure/sound/Sound$Source";
pub(super) const EFFECT: &str = "org/bukkit/Effect";
pub(super) const SOURCE: &str = "org/bukkit/SoundCategory";
pub(super) const SOURCES: [&str; 11] = ["MASTER", "MUSIC", "RECORDS", "WEATHER", "BLOCKS", "HOSTILE", "NEUTRAL", "PLAYERS", "AMBIENT", "VOICE", "UI"];
const EVENTS: &[(&str, i32)] = &[
    ("DISPENSER_DISPENSE", 1000),
    ("DISPENSER_FAIL", 1001),
    ("DISPENSER_PROJECTILE_LAUNCH", 1002),
    ("DOOR_TOGGLE", 1006),
    ("IRON_DOOR_TOGGLE", 1005),
    ("TRAPDOOR_TOGGLE", 1007),
    ("IRON_TRAPDOOR_TOGGLE", 1037),
    ("FENCE_GATE_TOGGLE", 1008),
    ("DOOR_CLOSE", 1012),
    ("IRON_DOOR_CLOSE", 1011),
    ("TRAPDOOR_CLOSE", 1013),
    ("IRON_TRAPDOOR_CLOSE", 1036),
    ("FENCE_GATE_CLOSE", 1014),
    ("ENDEREYE_LAUNCH", 1003),
    ("FIREWORK_SHOOT", 1004),
    ("EXTINGUISH", 1009),
    ("RECORD_PLAY", 1010),
    ("RECORD_STOP", 1011),
    ("GHAST_SHRIEK", 1015),
    ("GHAST_SHOOT", 1016),
    ("ENDER_DRAGON_SHOOT", 1017),
    ("BLAZE_SHOOT", 1018),
    ("ZOMBIE_CHEW_WOODEN_DOOR", 1019),
    ("ZOMBIE_CHEW_IRON_DOOR", 1020),
    ("ZOMBIE_DESTROY_DOOR", 1021),
    ("WITHER_BREAK_BLOCK", 1022),
    ("WITHER_SPAWNED", 1023),
    ("WITHER_SHOOT", 1024),
    ("BAT_TAKEOFF", 1025),
    ("ZOMBIE_INFECT", 1026),
    ("ZOMBIE_CONVERTED_TO_VILLAGER", 1027),
    ("ENDER_DRAGON_DEATH", 1028),
    ("ANVIL_BREAK", 1029),
    ("ANVIL_USE", 1030),
    ("ANVIL_LAND", 1031),
    ("PORTAL_TRAVEL", 1032),
    ("CHORUS_FLOWER_GROW", 1033),
    ("CHORUS_FLOWER_DEATH", 1034),
    ("BREWING_STAND_BREW", 1035),
    ("END_PORTAL_CREATED_IN_OVERWORLD", 1038),
    ("PHANTOM_BITE", 1039),
    ("ZOMBIE_CONVERTED_TO_DROWNED", 1040),
    ("HUSK_CONVERTED_TO_ZOMBIE", 1041),
    ("GRINDSTONE_USE", 1042),
    ("BOOK_PAGE_TURN", 1043),
    ("SMITHING_TABLE_USE", 1044),
    ("POINTED_DRIPSTONE_LAND", 1045),
    ("POINTED_DRIPSTONE_DRIP_LAVA_INTO_CAULDRON", 1046),
    ("POINTED_DRIPSTONE_DRIP_WATER_INTO_CAULDRON", 1047),
    ("SKELETON_CONVERTED_TO_STRAY", 1048),
    ("CRAFTER_CRAFT", 1049),
    ("CRAFTER_FAIL", 1050),
    ("WIND_CHARGE_SHOOT", 1051),
    ("SULFUR_SPIKE_LAND", 1052),
    ("SPELL_POTION_SPLASH", 1053),
    ("INSTANT_POTION_SPLASH", 1054),
    ("ICICLE_LAND", 1055),
    ("ZOMBIE_TO_FROSTBITE", 1056),
    ("FROSTBITE_TO_ZOMBIE", 1057),
    ("DROWNED_TO_ZOMBIE", 1058),
    ("COMPOSTER_FILL_ATTEMPT", 1500),
    ("LAVA_INTERACT", 1501),
    ("REDSTONE_TORCH_BURNOUT", 1502),
    ("END_PORTAL_FRAME_FILL", 1503),
    ("DRIPPING_DRIPSTONE", 1504),
    ("BONE_MEAL_USE", 1505),
    ("SMOKE_SHOOT", 2000),
    ("STEP_SOUND", 2001),
    ("DESTROY_BLOCK_WITH_SOUND", 2001),
    ("POTION_BREAK", 2002),
    ("ENDER_SIGNAL", 2003),
    ("MOBSPAWNER_FLAMES", 2004),
    ("ENDER_DRAGON_BREATH", 2006),
    ("INSTANT_POTION_BREAK", 2007),
    ("ENDER_DRAGON_DESTROY_BLOCK", 2008),
    ("SPONGE_DRY", 2009),
    ("WHITE_SMOKE_SHOOT", 2010),
    ("BEE_GROWTH", 2011),
    ("TURTLE_EGG_PLACEMENT", 2012),
    ("SMASH_ATTACK", 2013),
    ("DESTROY_BLOCK", 2014),
    ("ENDER_DRAGON_EGG_TELEPORT", 2015),
    ("SHULKER_TELEPORT", 2016),
    ("CONSUME_EFFECT_TELEPORT", 2017),
    ("ENDERMAN_TELEPORT", 2018),
    ("DESTROY_PROGRESS", 2019),
    ("DESTROY_PROGRESS_WITH_SOUND", 2020),
    ("END_GATEWAY_SPAWN", 3000),
    ("ENDER_DRAGON_GROWL", 3001),
    ("ELECTRIC_SPARK", 3002),
    ("COPPER_WAX_ON", 3003),
    ("COPPER_WAX_OFF", 3004),
    ("OXIDISED_COPPER_SCRAPE", 3005),
    ("SCULK_CHARGE", 3006),
    ("SCULK_SHRIEK", 3007),
    ("BRUSH_BLOCK_COMPLETE", 3008),
    ("EGG_CRACK", 3009),
    ("GUST_DUST", 3010),
    ("TRIAL_SPAWNER_SPAWN", 3011),
    ("TRIAL_SPAWNER_SPAWN_MOB_AT", 3012),
    ("TRIAL_SPAWNER_DETECT_PLAYER", 3013),
    ("TRIAL_SPAWNER_EJECT_ITEM", 3014),
    ("VAULT_ACTIVATE", 3015),
    ("VAULT_DEACTIVATE", 3016),
    ("VAULT_EJECT_ITEM", 3017),
    ("SPAWN_COBWEB", 3018),
    ("TRIAL_SPAWNER_DETECT_PLAYER_OMINOUS", 3019),
    ("TRIAL_SPAWNER_BECOME_OMINOUS", 3020),
    ("TRIAL_SPAWNER_SPAWN_ITEM", 3021),
    ("CLICK2", 1000),
    ("CLICK1", 1001),
    ("BOW_FIRE", 1002),
    ("SOUND_STOP_JUKEBOX_SONG", 1011),
    ("ENDERDRAGON_SHOOT", 1017),
    ("ZOMBIE_CONVERTED_VILLAGER", 1027),
    ("SOUND_WITH_CHARGE_SHOT", 1051),
    ("DRAGON_BREATH", 2006),
    ("VILLAGER_PLANT_GROW", 2005),
    ("SMOKE", 2000),
    ("SHOOT_WHITE_SMOKE", 2010),
];

pub(super) static EFFECT_NAMES:std::sync::LazyLock<Vec<&str>>=std::sync::LazyLock::new(||EVENTS.iter().map(|e|e.0).collect());

pub(super) fn canonical(name:&str)->&str{
    match name{
        "ENDERDRAGON_GROWL"=>"ENDER_DRAGON_GROWL",
        "PARTICLES_SCULK_CHARGE"=>"SCULK_CHARGE",
        "PARTICLES_SCULK_SHRIEK"=>"SCULK_SHRIEK",
        "PARTICLES_AND_SOUND_BRUSH_BLOCK_COMPLETE"=>"BRUSH_BLOCK_COMPLETE",
        "PARTICLES_EGG_CRACK"=>"EGG_CRACK",
        _=>name,
    }
}

fn effect_data(name:&str)->Option<&'static str>{
    Some(match name {
        "RECORD_PLAY"=>"org/bukkit/JukeboxSong",
        "SMOKE"|"SMOKE_SHOOT"|"SHOOT_WHITE_SMOKE"|"WHITE_SMOKE_SHOOT"=>super::worlds::FACE,
        "STEP_SOUND"|"DESTROY_BLOCK_WITH_SOUND"|"DESTROY_BLOCK"|"BRUSH_BLOCK_COMPLETE"=>super::block_data::BLOCK_DATA,
        "POTION_BREAK"|"INSTANT_POTION_BREAK"=>super::color::COLOR,
        "ELECTRIC_SPARK"=>"org/bukkit/Axis",
        "VILLAGER_PLANT_GROW"|"BONE_MEAL_USE"|"BEE_GROWTH"|"TURTLE_EGG_PLACEMENT"|"SMASH_ATTACK"|
        "TRIAL_SPAWNER_DETECT_PLAYER"|"TRIAL_SPAWNER_DETECT_PLAYER_OMINOUS"=>"java/lang/Integer",
        "EXTINGUISH"|"DRAGON_BREATH"|"ENDER_DRAGON_BREATH"|"COMPOSTER_FILL_ATTEMPT"|"TRIAL_SPAWNER_SPAWN"|"TRIAL_SPAWNER_SPAWN_MOB_AT"|
        "VAULT_ACTIVATE"|"VAULT_DEACTIVATE"|"TRIAL_SPAWNER_BECOME_OMINOUS"|"TRIAL_SPAWNER_SPAWN_ITEM"=>"java/lang/Boolean",
        _=>return None,
    })
}

fn channel(name:&str)->i32{
    let name=match name { "RECORD"=>"RECORDS","BLOCK"=>"BLOCKS","PLAYER"=>"PLAYERS",_=>name };
    SOURCES.iter().position(|&s|s==name).unwrap_or_default() as i32
}

fn kind(name: &str) -> Result<i32> {
    EVENTS.iter().find(|e| e.0 == name).map(|e| e.1)
        .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException", name))
}

impl Execution<'_> {
    pub(super) fn sound_group(&mut self,id:u16)->Result<Value>{
        let value=self.named(SOUND_GROUP,&id.to_string())?;
        self.put(value,"state",Value::Int(i32::from(id)))?;
        Ok(value)
    }

    fn group_sound(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>>{
        let state=calcite_data::BlockState::from_id(self.state_id(this)?).ok_or_else(Fault::null)?;
        let set=state.sounds();
        let sound=match m.name{
            "getVolume"=>return Ok(Some(Value::Float(set.volume))),
            "getPitch"=>return Ok(Some(Value::Float(set.pitch))),
            "getBreakSound"=>set.break_sound,
            "getPlaceSound"=>set.place_sound,
            "getStepSound"=>set.step_sound,
            "getHitSound"=>set.hit_sound,
            "getFallSound"=>set.fall_sound,
            _=>return Ok(None),
        };
        let name=match sound{
            Some(calcite_data::SoundEvent::Registered(id))=>(self.vm.environment.registry)("minecraft:sound_event").get(id as usize).copied(),
            Some(calcite_data::SoundEvent::Direct(name,_))=>Some(name),
            None=>None,
        };
        match name{
            Some(name)=>self.registry_entry(super::registry::SOUND,name).map(Some),
            None=>Ok(Some(Value::Null)),
        }
    }

    pub(super) fn sound_stop(&mut self,args:&[Value])->Result<(Option<String>,Option<i32>)>{
        use Value::Null;
        let Some(&first)=args.first() else{return Ok((None,None))};
        let class = self.vm.heap.class(first)?;
        let default_channel = (!matches!(class, STOP | ADVENTURE_SOUND)).then_some(0);
        let (sound,source)=match class{
            STOP|ADVENTURE_SOUND=>(self.field(first,"name"),self.field(first,"source")),
            SOURCE|ADVENTURE_SOURCE=>(Null,first),
            _=>(self.sound_key(first)?,args.get(1).copied().unwrap_or(Null)),
        };
        let name=if sound==Null{None}else{
            let key=self.text(sound)?;
            Some(if key.contains(':'){key.to_owned()}else{format!("minecraft:{key}")})
        };
        let channel = if source != Null {
            Some(channel(self.text(source)?))
        } else {
            default_channel
        };
        Ok((name, channel))
    }

    fn sound_key(&mut self,value:Value)->Result<Value>{
        let value=if self.is_instance(value,"java/util/function/Supplier")?{
            self.virtual_call(value,"get","()Ljava/lang/Object;",&[])?
        }else{value};
        if self.vm.heap.class(value)?==super::registry::SOUND{return Ok(self.field(value,"registryKey"));}
        if self.is_instance(value,"net/kyori/adventure/sound/Sound$Type")?{
            return self.virtual_call(value,"key","()Lnet/kyori/adventure/key/Key;",&[]);
        }
        Ok(value)
    }

    pub(super) fn effects(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if m.class==STOP || m.class==ADVENTURE_SOUND&&m.name=="asStop"{
            if matches!(m.name,"sound"|"source")&&this!=Null{return Ok(Some(self.field(this,if m.name=="sound"{"name"}else{"source"})));}
            let (name,source)=match m.name{
                "all"=>(Null,Null),
                "named"=>(self.sound_key(first()?)?,Null),
                "source"=>(Null,first()?),
                "namedOnSource"=>(self.sound_key(first()?)?,arg(args,1)?),
                "asStop"=>(self.field(this,"name"),self.field(this,"source")),
                _=>return Ok(None),
            };
            let stop=self.new_object(STOP)?;
            self.put(stop,"name",name)?;
            self.put(stop,"source",source)?;
            return Ok(Some(stop));
        }
        if m.class==SOUND_GROUP{return self.group_sound(m,this);}
        if m.class==EMITTER&&m.name=="self"{return Ok(Some(self.named(EMITTER,"self")?));}
        if m.class==SOUND_BUILDER||self.vm.heap.class(this).ok()==Some(SOUND_BUILDER){
            match m.name{
                "type"|"pitch"|"volume"|"source"|"seed"=>{
                    let value=match m.name{
                        "type"=>self.sound_key(first()?)?,
                        "seed" if m.descriptor.starts_with("(Ljava/util/OptionalLong;")=>self.field(first()?,"value"),
                        _=>first()?,
                    };
                    self.put(this,if m.name=="type"{"name"}else{m.name},value)?;
                    return Ok(Some(this));
                }
                "build"=>{
                    if self.field(this,"name")==Null{return Err(Fault::new("java/lang/IllegalStateException","A sound type is required"));}
                    return self.copy_object(this,ADVENTURE_SOUND).map(Some);
                }
                _=>return Ok(None),
            }
        }
        if m.class == ADVENTURE_SOUND {
            return Ok(Some(match m.name {
                "sound" if args.is_empty()||m.descriptor.starts_with("(Ljava/util/function/Consumer;")=>{
                    let builder=self.new_object(SOUND_BUILDER)?;
                    let master=self.enum_value(ADVENTURE_SOURCE,"MASTER")?;
                    self.put(builder,"source",master)?;
                    self.put(builder,"volume",Value::Float(1.0))?;
                    self.put(builder,"pitch",Value::Float(1.0))?;
                    if args.is_empty(){builder}else{
                        self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[builder])?;
                        self.virtual_call(builder,"build","()Lnet/kyori/adventure/sound/Sound;",&[])?
                    }
                }
                "sound" if args.len()==1=>self.copy_object(first()?,SOUND_BUILDER)?,
                "sound" if args.len()>=4=>{
                    let sound=self.new_object(ADVENTURE_SOUND)?;
                    let key=self.sound_key(first()?)?;
                    self.put(sound,"name",key)?;
                    for (&v,field) in args.iter().skip(1).zip(["source","volume","pitch","seed"]) {self.put(sound,field,v)?;}
                    sound
                }
                "name"|"source"|"volume"|"pitch"=>self.field(this,m.name),
                "seed"=>self.boxed("java/util/OptionalLong",self.field(this,"seed"))?,
                _=>return Ok(None),
            }));
        }
        if m.class == EFFECT {
            return Ok(Some(match m.name {
                "getId" => Int(kind(self.text(this)?)?),
                "getType"=>{
                    let id=kind(self.text(this)?)?;
                    self.enum_value("org/bukkit/Effect$Type",if id<1500{"SOUND"}else{"VISUAL"})?
                }
                "getData"=>{
                    if let Some(class)=effect_data(self.text(this)?){self.vm.heap.class_object(self.owner,class)?}else{Null}
                }
                "getById"=>{
                    let id=first()?.int()?;
                    if let Some((name,_))=EVENTS.iter().find(|e|e.1==id){self.enum_value(EFFECT,name)?}else{Null}
                }
                _=>return Ok(None),
            }));
        }
        let player = match self.vm.heap.class(this)? {
            PLAYER => Some(self.id(this)?),
            WORLD => None,
            _ => return Ok(None),
        };
        if self.vm.heap.class(first()?)?==ADVENTURE_SOUND {
            let object=first()?;
            let Some(uuid)=player else {return Ok(None)};
            let mut loc=self.server()?.location(uuid).ok_or_else(||Fault::new("java/lang/IllegalStateException","player offline"))?;
            if args.len()==2&&self.vm.heap.class(args[1])?!=EMITTER{
                loc=self.location(args[1])?;
            }
            if args.len()==4 {loc.position=[args[1].double()?,args[2].double()?,args[3].double()?];}
            let name=self.text(self.field(object,"name"))?.to_owned();
            let source=channel(self.text(self.field(object,"source"))?);
            let volume=self.field(object,"volume").float()?;
            let pitch=self.field(object,"pitch").float()?;
            let seed=self.field(object,"seed").long().ok();
            self.server()?.sound(player,loc,Sound{name,source,volume,pitch,seed});
            return Ok(Some(Null));
        }
        let origin=first()?;
        let loc = if self.is_instance(origin,"org/bukkit/entity/Entity")? {
            let id=self.id(origin)?;
            self.server()?.location(id).ok_or_else(||Fault::new("java/lang/IllegalStateException","entity is not in a world"))?
        } else { self.location(origin)? };
        let effect = arg(args, 1)?;
        if m.name == "playEffect" {
            let kind = kind(self.text(effect)?)?;
            let data = arg(args, 2)?;
            let data = if let Int(n)=data{n}else if data==Null{if kind==3002{-1}else{0}}else{
                match effect_data(self.text(effect)?) {
                    Some(super::block_data::BLOCK_DATA)=>i32::from(self.state_id(data)?),
                    Some(super::worlds::FACE|"org/bukkit/Axis")=>self.field(data,"ordinal").int()?,
                    Some(super::color::COLOR)=>self.field(data,"value").int()?&0x00ff_ffff,
                    Some("org/bukkit/JukeboxSong")=>{
                        let key=self.field(data,"registryKey");
                        (self.vm.environment.entry_id)("minecraft:jukebox_song",self.text(key)?.replace("music_disc_","").as_str()).unwrap_or_default() as i32
                    }
                    _=>self.field(data,"value").int().unwrap_or_default(),
                }
            };
            let radius = args.get(3).map(|v| v.int()).transpose()?;
            self.server()?.effect(player, loc, kind, data, radius);
        } else {
            let key = self.field(effect, "registryKey");
            let name = self.text(if key == Null { effect } else { key })?.to_owned();
            let source = arg(args, 2)?;
            let has_source = self.vm.heap.class(source).ok() == Some(SOURCE);
            let channel = if has_source {
                let name = self.text(source)?;
                channel(name)
            } else { 0 };
            let i = 2 + usize::from(has_source);
            let volume = arg(args, i)?.float()?;
            let pitch = arg(args, i + 1)?.float()?;
            let seed = args.get(i + 2).map(|v| v.long()).transpose()?;
            self.server()?.sound(player, loc, Sound { name, source: channel, volume, pitch, seed });
        }
        Ok(Some(Null))
    }
}
