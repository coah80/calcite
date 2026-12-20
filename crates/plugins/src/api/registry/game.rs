use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value,reference_type};
pub(crate) use super::super::keys::IDENTIFIER;

pub(crate) const CRAFT_SPAWN_CATEGORY: &str = "org/bukkit/craftbukkit/util/CraftSpawnCategory";
const MOB_CATEGORY: &str = "net/minecraft/world/entity/MobCategory";
const SPAWN_CATEGORY: &str = "org/bukkit/entity/SpawnCategory";
const CATEGORY_NAMES: [(&str, &str); 4] = [
    ("CREATURE", "ANIMAL"),
    ("WATER_CREATURE", "WATER_ANIMAL"),
    ("UNDERGROUND_WATER_CREATURE", "WATER_UNDERGROUND_CREATURE"),
    ("AXOLOTLS", "AXOLOTL"),
];

pub(crate) const CRAFT_REGISTRY:&str="org/bukkit/craftbukkit/CraftRegistry";
pub(in crate::api) const BUILTIN:&str="net/minecraft/core/registries/BuiltInRegistries";
pub(in crate::api) const REGISTRY:&str="net/minecraft/core/Registry";
pub(in crate::api) const DEFAULTED:&str="net/minecraft/core/DefaultedRegistry";
pub(in crate::api) const MAPPED:&str="net/minecraft/core/MappedRegistry";
pub(in crate::api) const DEFAULTED_MAPPED:&str="net/minecraft/core/DefaultedMappedRegistry";
pub(in crate::api) const WRITABLE:&str="net/minecraft/core/WritableRegistry";
pub(in crate::api) const GETTER:&str="net/minecraft/core/HolderGetter";
pub(in crate::api) const TAG_KEY:&str="net/minecraft/tags/TagKey";
pub(in crate::api) const NAMED_SET:&str="net/minecraft/core/HolderSet$Named";
pub(in crate::api) const ACCESS:&str="net/minecraft/core/RegistryAccess";
pub(in crate::api) const FROZEN:&str="net/minecraft/core/RegistryAccess$Frozen";
pub(in crate::api) const PROVIDER:&str="net/minecraft/core/HolderLookup$Provider";
pub(in crate::api) const VANILLA:&str="net/minecraft/data/registries/VanillaRegistries";
pub(in crate::api) const LOOKUP:&str="net/minecraft/core/HolderLookup$RegistryLookup";
pub(in crate::api) const HOLDER_LOOKUP:&str="net/minecraft/core/HolderLookup";
pub(in crate::api) const REGISTRIES:&str="net/minecraft/core/registries/Registries";
pub(crate) const RESOURCE_KEY:&str="net/minecraft/resources/ResourceKey";
pub(in crate::api) const BIOME:&str="net/minecraft/world/level/biome/Biome";
pub(in crate::api) const CLIMATE:&str="net/minecraft/world/level/biome/Biome$ClimateSettings";
pub(in crate::api) const EFFECTS:&str="net/minecraft/world/level/biome/BiomeSpecialEffects";
pub(in crate::api) const GAME_EVENT:&str="net/minecraft/world/level/gameevent/GameEvent";
pub(in crate::api) const ATTRIBUTES:&str="net/minecraft/world/entity/ai/attributes/Attributes";
pub(in crate::api) const ENTITY_TYPES:&str="net/minecraft/world/entity/EntityTypes";
pub(in crate::api) const ENTITY_TYPE:&str="net/minecraft/world/entity/EntityType";
pub(in crate::api) const HOLDER:&str="net/minecraft/core/Holder";
pub(in crate::api) const REFERENCE:&str="net/minecraft/core/Holder$Reference";
pub(in crate::api) const ITEM:&str="net/minecraft/world/item/Item";
pub(in crate::api) const ITEMS:&str="net/minecraft/world/item/Items";
pub(in crate::api) const BLOCK_ENTITY_TYPES:&str="net/minecraft/world/level/block/entity/BlockEntityTypes";
pub(in crate::api) const BLOCK_ENTITY_TYPE:&str="net/minecraft/world/level/block/entity/BlockEntityType";
const ENTRY_FIELDS:[(&str,&str,&str);4]=[
    (ITEMS,ITEM,"minecraft:item"),
    (ENTITY_TYPES,ENTITY_TYPE,"minecraft:entity_type"),
    (ENTITY_TYPE,ENTITY_TYPE,"minecraft:entity_type"),
    (BLOCK_ENTITY_TYPES,BLOCK_ENTITY_TYPE,"minecraft:block_entity_type"),
];

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,CRAFT_SPAWN_CATEGORY|CRAFT_REGISTRY|BUILTIN|REGISTRY|DEFAULTED|MAPPED|DEFAULTED_MAPPED|WRITABLE|GETTER|TAG_KEY|NAMED_SET|ITEM|ITEMS|ENTITY_TYPE|ENTITY_TYPES|BLOCK_ENTITY_TYPE|BLOCK_ENTITY_TYPES|ATTRIBUTES|GAME_EVENT|HOLDER|REFERENCE|IDENTIFIER|REGISTRIES|ACCESS|FROZEN|PROVIDER|LOOKUP|HOLDER_LOOKUP|RESOURCE_KEY)
}

fn entry_class(registry:&str)->Option<&'static str>{
    Some(match registry{
        "minecraft:item"=>ITEM,
        "minecraft:worldgen/biome"=>BIOME,
        "minecraft:command_argument_type"=>crate::api::brigadier::registry::ARGUMENT,
        "minecraft:block"=>super::blocks::BLOCK,
        "minecraft:entity_type"=>ENTITY_TYPE,
        "minecraft:block_entity_type"=>BLOCK_ENTITY_TYPE,
        "minecraft:dimension_type"=>super::super::moonrise::DIMENSION_TYPE,
        "minecraft:game_event"=>GAME_EVENT,
        "minecraft:mob_effect"=>super::super::potions::MOB_EFFECT,
        "minecraft:sound_event"=>"net/minecraft/sounds/SoundEvent",
        "minecraft:attribute"=>"net/minecraft/world/entity/ai/attributes/Attribute",
        "minecraft:particle_type"=>"net/minecraft/core/particles/ParticleType",
        "minecraft:villager_type"=>"net/minecraft/world/entity/npc/villager/VillagerType",
        "minecraft:villager_profession"=>"net/minecraft/world/entity/npc/villager/VillagerProfession",
        _=>return None,
    })
}

fn default_key(registry:&str)->Option<&'static str>{
    Some(match registry{
        "minecraft:block"|"minecraft:item"=>"minecraft:air",
        "minecraft:fluid"|"minecraft:chunk_status"=>"minecraft:empty",
        "minecraft:entity_type"=>"minecraft:pig",
        "minecraft:game_event"=>"minecraft:step",
        "minecraft:villager_type"=>"minecraft:plains",
        "minecraft:villager_profession"=>"minecraft:none",
        "minecraft:memory_module_type"|"minecraft:sensor_type"=>"minecraft:dummy",
        _=>return None,
    })
}

impl Execution<'_>{
    pub(in crate::api) fn entity_category(&mut self, entity_type: Value) -> Result<Value> {
        let kind = calcite_data::entity_type_id(self.text(entity_type)?).ok_or_else(|| Fault::invalid("unknown entity type"))?;
        self.enum_value(MOB_CATEGORY, &calcite_data::entity_types()[kind].category.to_ascii_uppercase())
    }

    pub(in crate::api) fn convert_spawn_category(&mut self, value: Value, bukkit: bool) -> Result<Value> {
        let name = self.text(value)?;
        let converted = CATEGORY_NAMES.iter().find_map(|&(mob, spawn)| {
            let (from, to) = if bukkit { (mob, spawn) } else { (spawn, mob) };
            (name == from).then_some(to)
        }).unwrap_or(name).to_owned();
        self.enum_value(if bukkit { SPAWN_CATEGORY } else { MOB_CATEGORY }, &converted)
    }

    pub(crate) fn resource_key(&mut self,registry:&str,id:&str)->Result<Value>{
        let key=self.named(RESOURCE_KEY,&format!("ResourceKey[{registry} / {id}]"))?;
        if self.field(key,"id")==Value::Null{
            let id=self.named(IDENTIFIER,id)?;
            let registry=self.named(IDENTIFIER,registry)?;
            self.put(key,"id",id)?;
            self.put(key,"registry",registry)?;
        }
        Ok(key)
    }

    pub(in crate::api) fn resource_key_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let id=|vm:&Self,key|vm.field(key,"id");
        Ok(Some(match m.name{
            "identifier"|"location"=>id(self,this),
            "registry"=>self.field(this,"registry"),
            "registryKey"=>self.resource_key("minecraft:root",&self.text(self.field(this,"registry"))?.to_owned())?,
            "isFor"=>(self.field(this,"registry")==id(self,arg(args,0)?)).into(),
            "codec" if this==Value::Null=>{
                let registry=id(self,arg(args,0)?);
                self.resource_key_codec(registry)?
            }
            "createRegistryKey"=>self.resource_key("minecraft:root",&self.text(arg(args,0)?)?.to_owned())?,
            "create"=>{
                let registry=self.text(id(self,arg(args,0)?))?.to_owned();
                self.resource_key(&registry,&self.text(arg(args,1)?)?.to_owned())?
            }
            _=>return Ok(None)
        }))
    }

    pub(in crate::api) fn registry_lookup(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        if !matches!(m.name,"lookup"|"lookupOrThrow"|"registry"|"registryOrThrow"){return Ok(None);}
        let id=self.text(self.field(arg(args,0)?,"id"))?.to_owned();
        let absent=(self.vm.environment.registry)(&id).is_empty();
        let value=if absent{Value::Null}else{self.named(REGISTRY,&id)?};
        if m.name.ends_with("OrThrow"){
            if absent{return Err(Fault::new("java/lang/IllegalStateException",format!("Missing registry {id}")));}
            Ok(Some(value))
        }else{self.boxed("java/util/Optional",value).map(Some)}
    }

    pub(in crate::api) fn tag_key(&mut self,registry:&str,name:&str)->Result<Value>{
        let constant=(TAG_KEY.to_owned(),format!("{registry}#{name}"));
        if let Some(&tag)=self.vm.heap.constants.get(&constant){return Ok(tag);}
        let tag=self.allocate(TAG_KEY,Data::Text(name.into()))?;
        let id=self.string(registry)?;
        self.put(tag,"registry",id)?;
        self.vm.heap.constants.insert(constant,tag);
        Ok(tag)
    }

    fn named_set(&mut self,registry:&str,name:&str)->Result<Value>{
        let key=self.tag_key(registry,name)?;
        let set=self.allocate(NAMED_SET,Data::Text(name.into()))?;
        self.put(set,"key",key)?;
        Ok(set)
    }

    pub(in crate::api) fn holder_tag_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let tag=if m.class==TAG_KEY{this}else{self.field(this,"key")};
        let registry=self.text(self.field(tag,"registry"))?.to_owned();
        let name=self.text(tag)?.to_owned();
        let value=match (m.class,m.name){
            (TAG_KEY,"location")=>self.named(IDENTIFIER,&name)?,
            (TAG_KEY,"registry")=>self.resource_key("minecraft:root",&registry)?,
            (TAG_KEY,"isFor")=>(self.field(arg(args,0)?,"id")!=Value::Null&&self.text(self.field(arg(args,0)?,"id"))?==registry).into(),
            (NAMED_SET,"key")=>tag,
            (NAMED_SET,"unwrapKey")=>self.boxed("java/util/Optional",tag)?,
            (NAMED_SET,"size"|"stream"|"iterator"|"contains"|"get")=>{
                let Some(class)=entry_class(&registry)else{return Ok(None)};
                let ids=self.server()?.tag_entries(&registry,&name).unwrap_or_default();
                let keys=(self.vm.environment.registry)(&registry);
                let entries=ids.into_iter().filter_map(|id|keys.get(id as usize).copied()).collect::<Vec<_>>();
                match m.name{
                    "size"=>Value::Int(entries.len() as i32),
                    "contains"=>{
                        let key=self.field(arg(args,0)?,"key");
                        let id=if key==Value::Null{None}else{Some(self.text(self.field(key,"id"))?.to_owned())};
                        id.is_some_and(|id|entries.contains(&id.as_str())).into()
                    }
                    "get"=>{
                        let key=entries.get(usize::try_from(arg(args,0)?.int()?).unwrap_or(usize::MAX)).copied()
                            .ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","holder set index"))?;
                        let value=self.named(class,key)?;
                        self.named_holder(&registry,key,value)?
                    }
                    _=>{
                        let holders=entries.into_iter().map(|key|{let value=self.named(class,key)?;self.named_holder(&registry,key,value)}).collect::<Result<_>>()?;
                        self.registry_elements(m.name,holders)?
                    }
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn named_holder(&mut self,registry:&str,key:&str,value:Value)->Result<Value>{
        let holder=self.named(REFERENCE,&format!("{registry}/{key}"))?;
        let resource=self.resource_key(registry,key)?;
        self.put(holder,"key",resource)?;
        self.put(holder,"value",value)?;
        Ok(holder)
    }

    pub(in crate::api) fn built_in_registry(&mut self,field:Member<'_>)->Result<Value>{
        let id=if field.class==REGISTRIES&&let Some((_,registry,_))=super::TYPES.iter().find(|(name,_,_)|*name==field.name){
            (*registry).to_owned()
        }else{format!("minecraft:{}",field.name.to_ascii_lowercase())};
        let class=reference_type(field.descriptor).unwrap_or(REGISTRY);
        if field.class==BUILTIN&&matches!(field.name,"REGISTRY"|"WRITABLE_REGISTRY"){return self.named(REGISTRY,"minecraft:root");}
        if field.class==GAME_EVENT&&matches!(class,HOLDER|REFERENCE)&&calcite_data::GameEvent::from_name(&id).is_some(){
            let value=self.named(GAME_EVENT,&id)?;
            return self.named_holder("minecraft:game_event",&id,value);
        }
        if field.class==ATTRIBUTES&&matches!(class,HOLDER|REFERENCE)&&(self.vm.environment.entry_id)("minecraft:attribute",&id).is_some(){
            return self.attribute_holder(&id);
        }
        if let Some(&(_,entry,registry))=ENTRY_FIELDS.iter().find(|(holder,entry,_)|*holder==field.class&&*entry==class)
            &&(self.vm.environment.entry_id)(registry,&id).is_some(){
            return self.named(entry,&id);
        }
        if field.class==REGISTRIES&&class==RESOURCE_KEY{
            let worldgen=id.replacen("minecraft:","minecraft:worldgen/",1);
            let known=if matches!(field.name,"DIMENSION"|"LEVEL_STEM"){Some("minecraft:dimension")}
                else{[id.as_str(),worldgen.as_str()].into_iter().find(|id|!(self.vm.environment.registry)(id).is_empty())};
            if let Some(known)=known{return self.resource_key("minecraft:root",known);}
        }
        if !matches!(class,REGISTRY|DEFAULTED)||(self.vm.environment.registry)(&id).is_empty(){
            return Err(Fault::new("java/lang/NoSuchFieldError",field.to_string()));
        }
        self.named(class,&id)
    }

    pub(in crate::api) fn holder_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let key = self.field(this,"key");
        let value = match m.name {
            "value" => self.field(this,"value"),
            "key" => key,
            "unwrapKey" => self.boxed("java/util/Optional",key)?,
            "isBound" => (self.field(this,"value") != Value::Null).into(),
            "is" if args.len()==1 && self.vm.heap.class(args[0]).ok()==Some(RESOURCE_KEY) => (args[0]==key).into(),
            "is" if args.len()==1 && self.vm.heap.class(args[0]).ok()==Some(IDENTIFIER) => self.equal(args[0],self.field(key,"id")).into(),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn game_registry_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        if m.name=="<init>"&&matches!(m.class,MAPPED|DEFAULTED_MAPPED){
            let key=if m.class==MAPPED{first()?}else{arg(args,1)?};
            let id=self.text(self.field(key,"id"))?.to_owned();
            self.object_mut(this)?.data=Data::Text(id.into());
            return Ok(Some(Value::Null));
        }
        let registry=self.text(this)?.to_owned();
        let keys=(self.vm.environment.registry)(&registry);
        let lookup=self.vm.environment.entry_id;
        let key_id=|vm:&Self,value|if vm.vm.heap.class(value).ok()==Some(RESOURCE_KEY){
            if vm.text(vm.field(value,"registry")).ok()==Some(&registry){vm.field(value,"id")}else{Value::Null}
        }else{value};
        let lookup_key=|vm:&Self,value|vm.text(key_id(vm,value)).ok().and_then(|key|lookup(&registry,key));
        let result=match m.name{
            "getValue"|"get"|"getOptional"|"getOrThrow"|"getValueOrThrow" if registry=="minecraft:root"=>{
                let key=self.text(key_id(self,first()?))?.to_owned();
                let mut value=if (self.vm.environment.registry)(&key).is_empty(){Value::Null}else{self.named(REGISTRY,&key)?};
                if matches!(m.name,"get"|"getOrThrow")&&value!=Value::Null{value=self.named_holder(&registry,&key,value)?;}
                if m.name.ends_with("OrThrow")&&value==Value::Null{return Err(Fault::new("java/lang/IllegalStateException","Missing registry"));}
                if matches!(m.name,"getOptional"|"get"){self.boxed("java/util/Optional",value)?}else{value}
            }
            "holderByNameCodec" if entry_class(&registry).is_some()=>{
                let codec=self.named(super::super::codecs::CODEC,&registry)?;
                let class=self.string(entry_class(&registry).ok_or_else(||Fault::missing(&m))?)?;
                self.put(codec,"holderClass",class)?;
                codec
            }
            "getDefaultKey"=>{
                let key=default_key(&registry).ok_or_else(||Fault::missing(&m))?;
                self.named(IDENTIFIER,key)?
            }
            "createRegistrationLookup"=>this,
            "getTags"|"listTags"=>{
                let names=self.server()?.tag_names(&registry);
                let sets=names.iter().map(|name|self.named_set(&registry,name)).collect::<Result<_>>()?;
                self.registry_elements("stream",sets)?
            }
            "getTagNames"|"listTagIds"=>{
                let names=self.server()?.tag_names(&registry);
                let tags=names.iter().map(|name|self.tag_key(&registry,name)).collect::<Result<_>>()?;
                self.registry_elements("stream",tags)?
            }
            "get"|"getOrThrow"|"getTag" if args.len()==1&&self.vm.heap.class(first()?).ok()==Some(TAG_KEY)=>{
                let name=self.text(first()?)?.to_owned();
                let known=self.server()?.tag_entries(&registry,&name).is_some();
                let set=if known{self.named_set(&registry,&name)?}else{Value::Null};
                if m.name=="getOrThrow"{
                    if !known{return Err(Fault::new("java/lang/IllegalStateException",format!("Missing tag {name}")));}
                    set
                }else{self.boxed("java/util/Optional",set)?}
            }
            "size"=>Value::Int(keys.len() as i32),
            "key"=>self.resource_key("minecraft:root",&registry)?,
            "listElementIds"|"registryKeySet"=>{
                let ids=keys.iter().map(|key|self.resource_key(&registry,key)).collect::<Result<_>>()?;
                if m.name=="listElementIds"{self.registry_elements("stream",ids)?}
                else{let set=self.set(ids)?;self.put(set,"immutable",true.into())?;set}
            }
            "keySet"=>{
                let names=keys.iter().map(|key|self.named(IDENTIFIER,key)).collect::<Result<_>>()?;
                let set=self.set(names)?;
                self.put(set,"immutable",true.into())?;
                set
            }
            "entrySet"=>{
                let Some(class)=entry_class(&registry)else{return Ok(None)};
                let mut entries=Vec::with_capacity(keys.len());
                for key in keys{
                    let entry=self.allocate("java/util/AbstractMap$SimpleImmutableEntry",Data::Empty)?;
                    let id=self.resource_key(&registry,key)?;
                    let value=self.named(class,key)?;
                    self.put(entry,"key",id)?;
                    self.put(entry,"value",value)?;
                    entries.push(entry);
                }
                let set=self.set(entries)?;
                self.put(set,"immutable",true.into())?;
                set
            }
            "containsKey"=>lookup_key(self,first()?).is_some().into(),
            "getKey"|"getId"=>{
                let value=first()?;
                let id=self.text(value).ok().and_then(|key|lookup(&registry,key));
                if m.name=="getId"{Value::Int(id.map_or(-1,|v|v as i32))}
                else if let Some(key)=id.and_then(|i|keys.get(i as usize)){self.named(IDENTIFIER,key)?}
                else{Value::Null}
            }
            "get"|"getOrThrow"|"getHolder"|"getHolderOrThrow"|"getValue"|"getOptional"|"byId"|"getValueOrThrow"=>{
                let Some(class)=entry_class(&registry)else{return Ok(None)};
                let index=if m.name=="byId"||m.descriptor.starts_with("(I)"){usize::try_from(first()?.int()?).ok()}
                    else{lookup_key(self,first()?).map(|n|n as usize)};
                let value=if let Some(key)=index.and_then(|i|keys.get(i)){
                    let value = self.named(class,key)?;
                    if matches!(m.name,"get"|"getOrThrow"|"getHolder"|"getHolderOrThrow") {
                        self.named_holder(&registry,key,value)?
                    } else { value }
                } else {Value::Null};
                if m.name.ends_with("OrThrow")&&value==Value::Null{return Err(Fault::new("java/lang/IllegalStateException","Missing registry entry"));}
                if matches!(m.name,"getOptional"|"get"|"getHolder"){self.boxed("java/util/Optional",value)?}else{value}
            }
            "iterator"|"stream"=>{
                let Some(class)=entry_class(&registry)else{return Ok(None)};
                let values=keys.iter().map(|key|self.named(class,key)).collect::<Result<_>>()?;
                self.registry_elements(m.name,values)?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

impl Execution<'_>{
    pub(in crate::api) fn block_entity_type_valid(&mut self,this:Value,state:Value)->Result<Value>{
        let state=u16::try_from(self.field(state,"state").int()?).ok().and_then(calcite_data::BlockState::from_id)
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid block state"))?;
        let id=(self.vm.environment.entry_id)("minecraft:block_entity_type",self.text(this)?);
        Ok((id.is_some()&&state.block_entity_type().map(u32::from)==id).into())
    }

    pub(in crate::api) fn biome_api(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>>{
        let key=self.text(this)?.to_owned();
        let data=self.server()?.biome_properties(&key).ok_or_else(||Fault::new("java/lang/IllegalStateException","unregistered biome"))?;
        Ok(Some(match (m.class,m.name){
            (BIOME,"getBaseTemperature")|(CLIMATE,"temperature")=>Value::Float(data.temperature),
            (CLIMATE,"downfall")=>Value::Float(data.downfall),
            (BIOME,"getSpecialEffects")=>self.named(EFFECTS,&key)?,
            (EFFECTS,"waterColor")=>Value::Int(data.water_color),
            (EFFECTS,"grassColorModifier")=>self.enum_value(super::super::moonrise::GRASS_MODIFIER,super::super::moonrise::biome_grass_modifier(&key))?,
            (EFFECTS,"grassColorOverride"|"foliageColorOverride"|"dryFoliageColorOverride")=>{
                let color=match m.name{
                    "grassColorOverride"=>data.grass_color,
                    "foliageColorOverride"=>data.foliage_color,
                    _=>data.dry_foliage_color,
                };
                let value=match color{Some(rgb)=>self.boxed("java/lang/Integer",Value::Int(rgb))?,None=>Value::Null};
                self.boxed("java/util/Optional",value)?
            }
            _=>return Ok(None)
        }))
    }
}
