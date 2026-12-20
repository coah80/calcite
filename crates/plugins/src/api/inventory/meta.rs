use calcite_nbt::{Compound,Tag};

use super::{STACK,banner,equippable,firework,material_id,set_tag};
use crate::{Item,Message,message_tag};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const FACTORY:&str="org/bukkit/inventory/ItemFactory";
const DEFAULT_LEATHER:i32=0xa06540;
const META:&str="org/bukkit/inventory/meta/ItemMeta";
const REPAIR:&str="org/bukkit/inventory/meta/Repairable";
const DAMAGEABLE:&str="org/bukkit/inventory/meta/Damageable";
const BANNER_META:&str="org/bukkit/inventory/meta/BannerMeta";
const BLOCK_META:&str="org/bukkit/inventory/meta/BlockStateMeta";
const EGG_META: &str = "org/bukkit/inventory/meta/SpawnEggMeta";
const ENTITY_DATA: &str = "minecraft:entity_data";
const BOOK_META:&str="org/bukkit/inventory/meta/BookMeta";
const SKULL_META:&str="org/bukkit/inventory/meta/SkullMeta";
const INSTRUMENT_META:&str="org/bukkit/inventory/meta/MusicInstrumentMeta";
const INSTRUMENT:&str="minecraft:instrument";
const POTION_META:&str="org/bukkit/inventory/meta/PotionMeta";
const LEATHER_META:&str="org/bukkit/inventory/meta/LeatherArmorMeta";
const ARMOR_META:&str="org/bukkit/inventory/meta/ArmorMeta";
const STORAGE_META:&str="org/bukkit/inventory/meta/EnchantmentStorageMeta";
const MAP_META:&str="org/bukkit/inventory/meta/MapMeta";
const MAP_ID:&str="minecraft:map_id";
const MAP_COLOR:&str="minecraft:map_color";
const MAP_PROCESSING:&str="minecraft:map_post_processing";
const CUSTOM_NAME:&str="minecraft:custom_name";
const ITEM_NAME:&str="minecraft:item_name";
const LORE:&str="minecraft:lore";
use super::model::{self,KEY as MODEL};
const UNBREAKABLE:&str="minecraft:unbreakable";
const GLINT:&str="minecraft:enchantment_glint_override";
const DAMAGE_RESISTANT:&str="minecraft:damage_resistant";
const FIRE:&str="#minecraft:is_fire";

pub(super) fn is_meta(class:&str)->bool{
    if super::meta_extra::is_extra(class){return true;}
    matches!(class,super::CRAFT_META|firework::ROCKET|firework::STAR|META|DAMAGEABLE|REPAIR|BLOCK_META|EGG_META|BANNER_META|BOOK_META|SKULL_META|POTION_META|INSTRUMENT_META|LEATHER_META|ARMOR_META|STORAGE_META|MAP_META)
}

fn meta_class(item:&Item)->&'static str{
    match item.kind.strip_prefix("minecraft:").unwrap_or(&item.kind){
        "shield"|"spawner"=>BLOCK_META,
        name if name.ends_with("_spawn_egg") => EGG_META,
        name if super::containers::container_class(name)!=super::containers::CONTAINER=>BLOCK_META,
        name if name.ends_with("_banner")=>BANNER_META,
        "firework_star"=>firework::STAR,
        "firework_rocket"=>firework::ROCKET,
        "written_book"|"writable_book"=>BOOK_META,
        "enchanted_book"=>STORAGE_META,
        "player_head"=>SKULL_META,
        "goat_horn"=>INSTRUMENT_META,
        "filled_map"=>MAP_META,
        "potion"|"splash_potion"|"lingering_potion"|"tipped_arrow"=>POTION_META,
        name if name.starts_with("leather_")=>LEATHER_META,
        name if ["_helmet","_chestplate","_leggings","_boots"].iter().any(|slot|name.ends_with(slot))=>ARMOR_META,
        name if let Some(ty)=super::meta_extra::extra_class(name)=>ty,
        _=>META,
    }
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    is_meta(name)&&matches!(target,super::CRAFT_META|META|DAMAGEABLE|REPAIR|"org/bukkit/persistence/PersistentDataHolder"|"org/bukkit/configuration/serialization/ConfigurationSerializable")
        || name==LEATHER_META&&matches!(target,ARMOR_META|"org/bukkit/inventory/meta/ColorableArmorMeta")
        || name==STACK&&matches!(target,"org/bukkit/configuration/serialization/ConfigurationSerializable"|"io/papermc/paper/persistence/PersistentDataViewHolder")
}

fn invalid(message:impl Into<String>)->Fault{Fault::new("java/lang/IllegalArgumentException",message)}

fn integer(name:&str)->Option<&'static str>{
    Some(match name.get(3..)?{
        "Damage"|"Durability"=>"minecraft:damage",
        "MaxDamage"=>"minecraft:max_damage",
        "RepairCost"=>"minecraft:repair_cost",
        "MaxStackSize"=>"minecraft:max_stack_size",
        "Enchantable"=>"minecraft:enchantable",
        _=>return None,
    })
}

impl Execution<'_>{
    pub(in crate::api) fn legacy_meta(&mut self,map:Value)->Result<Value>{
        let mut data=Compound::new();
        let text=|value|->Result<Tag>{
            let raw=self.text(value)?;
            Ok(serde_json::from_str(raw).map(|json|calcite_nbt::json_to_tag(&json))
                .unwrap_or_else(|_|message_tag(&Message::legacy(raw,'§'))))
        };
        for (name,key) in [("display-name",CUSTOM_NAME),("item-name",ITEM_NAME)]{
            let value=self.section_value(map,name);
            if value!=Value::Null{data.insert(key.into(),text(value)?);}
        }
        let lore=self.section_value(map,"lore");
        if lore!=Value::Null{
            let lines=self.vm.heap.values(lore)?.iter().map(|&v|text(v)).collect::<Result<_>>()?;
            data.insert(LORE.into(),Tag::List(lines));
        }
        if self.field(self.section_value(map,"Unbreakable"),"value").truth(){
            data.insert(UNBREAKABLE.into(),Tag::Compound(Compound::new()));
        }
        let mut item=Item{kind:"minecraft:stone".into(),amount:1,encoded:Vec::new()};
        item.set_components(&data)?;
        self.meta_value(item)
    }

    pub(in crate::api) fn meta_value(&mut self,item:Item)->Result<Value>{
        if item.kind=="minecraft:air"{return Ok(Value::Null);}
        self.allocate(meta_class(&item),Data::Item(Box::new(item)))
    }

    fn apply_meta(&mut self,stack:Value,meta:Value)->Result<bool>{
        let mut item=self.item_data(stack)?.clone();
        if item.kind=="minecraft:air"{return Ok(false);}
        if meta==Value::Null{item.encoded.clear();}
        else{
            let source=self.item_data(meta)?;
            if meta_class(source)!=META&&meta_class(&item)!=meta_class(source){return Ok(false);}
            item.encoded.clone_from(&source.encoded);
        }
        self.replace_item(stack,item)?;
        Ok(true)
    }

    pub(super) fn item_factory(&mut self,m:Member<'_>,_this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let arg_item=|vm:&Self,v:Value|->Result<Item>{
            if let Ok(item)=vm.item_data(v){return Ok(item.clone());}
            Ok(Item{kind:material_id(vm.text(v)?),amount:1,encoded:vec![]})
        };
        let first=||arg(args,0);
        let value=match m.name{
            "createItemStack"=>{
                let input=self.text(first()?)?;
                let (item,used)=self.server()?.parse_item(input).map_err(invalid)?;
                if used!=input.len(){return Err(invalid("trailing item data"));}
                self.item_value(item)?
            }
            "getItemMeta"=>self.meta_value(arg_item(self,first()?)?)?,
            "getDefaultLeatherColor"=>self.color(DEFAULT_LEATHER|!0xffffff)?,
            "isApplicable"|"asMetaFor"=>{
                let source=self.item_data(first()?)?.clone();
                let mut target=arg_item(self,arg(args,1)?)?;
                if m.name=="isApplicable"{(meta_class(&source)==META||meta_class(&source)==meta_class(&target)).into()}
                else{target.encoded=source.encoded;self.meta_value(target)?}
            }
            "equals" if args.len()==2=>{
                let lhs=first()?;
                let rhs=arg(args,1)?;
                let components=|v|if v==Null{Ok(Compound::new())}else{self.item_data(v)?.components().map_err(Fault::from)};
                (components(lhs)?==components(rhs)?).into()
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn serialize_item(&mut self,this:Value)->Result<Value>{
        let mut data=self.item_data(this)?.to_nbt()?;
        data.insert("DataVersion".into(),Tag::Int(self.vm.environment.data_version));
        let bytes=self.compress_nbt(&data)?;
        self.allocate("[B",Data::Bytes(bytes))
    }

    pub(in crate::api) fn deserialize_item(&mut self,input:Value)->Result<Value>{
        let (data,_)=self.decompress_nbt(&self.bytes(input)?.to_vec(),2<<20)?;
        if data.int("DataVersion").is_some_and(|v|v>self.vm.environment.data_version){return Err(invalid("item comes from a newer server"));}
        let item=Item::from_nbt(&data)?;
        if (self.vm.environment.entry_id)(super::ITEMS,&item.kind).is_none(){return Err(invalid("unknown item"));}
        self.item_value(item)
    }

    pub(super) fn stack_meta(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match m.name{
            "getItemMeta"=>self.meta_value(self.item_data(this)?.clone())?,
            "setItemMeta"=>self.apply_meta(this,first()?)?.into(),
            "hasItemMeta"=>(!self.item_data(this)?.encoded.is_empty()).into(),
            "editMeta"|"editPersistentDataContainer"=>{
                let meta=self.meta_value(self.item_data(this)?.clone())?;
                if meta==Null||args.len()==2&&!self.is_instance(meta,&self.text(first()?)?.to_owned())?{return Ok(Some(false.into()));}
                let editing=m.name=="editPersistentDataContainer";
                let value=if editing{self.data_view(meta,true)?}else{meta};
                let action=args.last().copied().ok_or_else(Fault::null)?;
                let result=self.virtual_call(action,"accept","(Ljava/lang/Object;)V",&[value]);
                if editing{self.put(value,"expired",true.into())?;}
                result?;
                self.apply_meta(this,meta)?.into()
            }
            "getPersistentDataContainer"=>self.data_view(this,false)?,
            "serializeAsBytes"=>self.serialize_item(this)?,
            "deserializeBytes"=>self.deserialize_item(first()?)?,
            "displayName"|"effectiveName" if args.is_empty()=>{
                let data=self.item_data(this)?.components()?;
                let name=data.get(CUSTOM_NAME).or_else(||data.get(ITEM_NAME)).map(Message::from_tag)
                    .unwrap_or_else(||Message::literal(&self.item_data(this).map_or_else(|_|String::new(),|item|item.kind.trim_start_matches("minecraft:").replace('_'," "))));
                self.component(name)?
            }
            "clone"=>self.item_value(self.item_data(this)?.clone())?,
            "getDurability"|"setDurability"|"getItemFlags"|"addItemFlags"|"removeItemFlags"|"hasItemFlag"|"lore"|"getLore"|"setLore"|"getEnchantments"|"getEnchantmentLevel"|"containsEnchantment"|"addEnchantment"|"addUnsafeEnchantment"|"removeEnchantment"|"removeEnchantments"=>return self.item_meta(m,this,args),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    fn serialize_meta(&mut self,this:Value,data:&Compound)->Result<Value>{
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
        let kind=match meta_class(self.item_data(this)?){
            BANNER_META=>"BANNER",BLOCK_META=>"TILE_ENTITY",SKULL_META=>"SKULL",LEATHER_META=>"LEATHER_ARMOR",ARMOR_META=>"ARMOR",
            POTION_META=>"POTION",STORAGE_META=>"ENCHANTED",INSTRUMENT_META=>"MUSIC_INSTRUMENT",MAP_META=>"MAP",
            firework::ROCKET=>"FIREWORK",firework::STAR=>"FIREWORK_EFFECT",
            BOOK_META if self.item_data(this)?.kind=="minecraft:written_book"=>"BOOK_SIGNED",
            BOOK_META=>"BOOK",_=>"UNSPECIFIC",
        };
        let kind=self.string(kind)?;
        self.map_property(map,"meta-type",kind)?;
        for (name,key) in [("display-name",CUSTOM_NAME),("item-name",ITEM_NAME)]{
            if let Some(tag)=data.get(key){
                let json=self.string(Message::from_tag(tag).json())?;
                self.map_property(map,name,json)?;
            }
        }
        if let Some(lines)=data.list(LORE).filter(|lines|!lines.is_empty()){
            let lines=lines.iter().map(|tag|self.string(Message::from_tag(tag).json())).collect::<Result<Vec<_>>>()?;
            let lore=self.list(lines)?;
            self.map_property(map,"lore",lore)?;
        }
        if data.contains_key(UNBREAKABLE){
            let flag=self.boxed("java/lang/Boolean",true.into())?;
            self.map_property(map,"Unbreakable",flag)?;
        }
        Ok(map)
    }

    fn item_text(&mut self,value:&Tag,legacy:bool)->Result<Value>{
        let message=Message::from_tag(value);
        if legacy{self.string(message.serialize_legacy('§',true,true))}else{self.component(message)}
    }

    pub(in crate::api) fn item_meta(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let mut data=self.item_data(this)?.components()?;
        let mut save=false;
        let value=match m.name{
            "clone"=>self.meta_value(self.item_data(this)?.clone())?,
            "equalsCommon"=>{
                let other=first()?;
                (other!=Null&&self.item_data(other)?.components()?==data).into()
            }
            "getSpawnedType" | "getCustomSpawnedType" if self.vm.heap.class(this)? == EGG_META => {
                let custom = data.compound(ENTITY_DATA).and_then(|tag| tag.string("id"));
                let key = if custom.is_some() || m.name == "getCustomSpawnedType" { custom } else {
                    let stack = self.item_data(this)?.stack().ok_or_else(|| invalid("invalid spawn egg"))?;
                    match stack.component(ENTITY_DATA).map(|value| value.field(0)) {
                        Some(calcite_items::Value::Reference(id)) => Some(calcite_data::entity_types()[*id as usize].name),
                        _ => None,
                    }
                };
                match key { Some(key) => self.registry_entry(crate::api::entities::ENTITY_TYPE,key)?, None => Null }
            }
            "setSpawnedType" | "setCustomSpawnedType" if self.vm.heap.class(this)? == EGG_META => {
                let ty = first()?;
                let tag = if ty == Null { None } else {
                    let mut entity = data.compound(ENTITY_DATA).cloned().unwrap_or_default();
                    entity.insert("id".into(),Tag::String(self.spawned_type_key(ty)?.into()));
                    Some(Tag::Compound(entity))
                };
                set_tag(&mut data,ENTITY_DATA,tag);
                save=true;
                Null
            }
            "setInstrument"=>{
                let instrument=first()?;
                let tag=if instrument==Null{None}else{Some(Tag::String(self.text(self.field(instrument,"registryKey"))?.to_owned()))};
                set_tag(&mut data,INSTRUMENT,tag);
                save=true;
                Null
            }
            "getInstrument"=>match data.string(INSTRUMENT){
                Some(key)=>self.registry_entry("org/bukkit/MusicInstrument",key)?,
                None=>Null,
            },
            "hasInstrument"=>data.contains_key(INSTRUMENT).into(),
            "hasDisplayName"|"hasCustomName"|"hasLocationName"=>data.contains_key(CUSTOM_NAME).into(),
            "hasItemName"=>data.contains_key(ITEM_NAME).into(),
            "hasLore"=>data.list(LORE).is_some_and(|list|!list.is_empty()).into(),
            "getPersistentDataContainer"=>self.data_view(this,true)?,
            "setDisplayName"|"getDisplayName"|"displayName"|"customName"|"getItemName"|"setItemName"|"itemName"|"getLocationName"|"setLocationName"=>{
                let key=if m.name.to_ascii_lowercase().contains("itemname"){ITEM_NAME}else{CUSTOM_NAME};
                if args.is_empty(){
                    if let Some(value)=data.get(key){self.item_text(value,m.name.starts_with("get"))?}
                    else if m.name.starts_with("get")&&m.name!="getLocationName"{self.string("")?}else{Null}
                }else{
                    let tag=if first()?==Null{None}else{Some(message_tag(&self.message(first()?)?))};
                    set_tag(&mut data,key,tag);
                    save=true;
                    Null
                }
            }
            "getLore"|"lore"|"setLore"=>{
                if args.is_empty(){
                    if let Some(tags)=data.list(LORE){
                        let values=tags.iter().map(|tag|self.item_text(tag,m.name=="getLore")).collect::<Result<Vec<_>>>()?;
                        self.list(values)?
                    }else{Null}
                }else{
                    let tags=self.lore_tags(first()?)?;
                    set_tag(&mut data,LORE,(!tags.is_empty()).then_some(Tag::List(tags)));
                    save=true;
                    Null
                }
            }
            "serialize" if args.is_empty()=>self.serialize_meta(this,&data)?,
            "hasEquippable"=>data.contains_key(equippable::KEY).into(),
            "getEquippable"=>self.equippable_value(data.compound(equippable::KEY))?,
            "setEquippable"=>{
                let value=if first()?==Null{None}else{Some(self.equippable_tag(first()?)?)};
                set_tag(&mut data,equippable::KEY,value);
                save=true;
                Null
            }
            "hasCustomModelDataComponent"=>data.contains_key(MODEL).into(),
            "getCustomModelDataComponent"=>self.model_value(model::META,data.compound(MODEL))?,
            "setCustomModelDataComponent"=>{
                let value=if first()?==Null{None}else{Some(Tag::Compound(self.model_data(first()?)?))};
                set_tag(&mut data,MODEL,value);
                save=true;
                Null
            }
            "hasCustomModelData"=>data.compound(MODEL).and_then(|o|o.list("floats")).is_some_and(|numbers|!numbers.is_empty()).into(),
            "getCustomModelData"=>Int(data.compound(MODEL).and_then(|o|o.list("floats")) .and_then(|a|a.first()).and_then(Tag::float_value)
                .ok_or_else(||Fault::new("java/lang/IllegalStateException","item has no custom model data"))? as i32),
            "setCustomModelData"=>{
                let value=if first()?==Null{None}else{
                    let model=self.adapt(first()?,"I")?.int()?;
                    let mut compound=Compound::new();
                    compound.insert("floats".into(),Tag::List(vec![Tag::Float(model as f32)]));
                    Some(Tag::Compound(compound))
                };
                set_tag(&mut data,MODEL,value);
                save=true;
                Null
            }
            "getItemModel"|"setItemModel"|"hasItemModel"|"getTooltipStyle"|"setTooltipStyle"|"hasTooltipStyle"|"getRarity"|"setRarity"|"hasRarity"=>{
                let rarity=m.name.ends_with("Rarity");
                let key=if rarity{"minecraft:rarity"}else if m.name.ends_with("ItemModel"){"minecraft:item_model"}else{"minecraft:tooltip_style"};
                if m.name.starts_with("has"){data.contains_key(key).into()}
                else if m.name.starts_with("get"){
                    match data.string(key){
                        Some(name) if rarity=>self.enum_value("org/bukkit/inventory/ItemRarity",&name.to_ascii_uppercase())?,
                        Some(name)=>self.key(name)?,
                        None=>Null,
                    }
                }else{
                    let tag=if first()?==Null{None}else{Some(Tag::String(self.text(first()?)?.to_ascii_lowercase()))};
                    set_tag(&mut data,key,tag);
                    save=true;
                    Null
                }
            }
            "isGlider"=>data.contains_key("minecraft:glider").into(),
            "setGlider"=>{
                set_tag(&mut data,"minecraft:glider",first()?.truth().then(||Tag::Compound(Compound::new())));
                save=true;
                Null
            }
            "isUnbreakable"=>data.contains_key(UNBREAKABLE).into(),
            "setUnbreakable"=>{
                set_tag(&mut data,UNBREAKABLE,first()?.truth().then(||Tag::Compound(Compound::new())));
                save=true;
                Null
            }
            "hasEnchantmentGlintOverride"=>data.contains_key(GLINT).into(),
            "getEnchantmentGlintOverride"=>match data.boolean(GLINT){Some(b)=>self.boxed("java/lang/Boolean",b.into())?,None=>Null},
            "setEnchantmentGlintOverride"=>{
                let tag=if first()?==Null{None}else{Some(Tag::Byte(self.adapt(first()?,"Z")?.truth() as i8))};
                set_tag(&mut data,GLINT,tag);
                save=true;
                Null
            }
            name if integer(name).is_some() && matches!(name.get(..3),Some("has"|"set"|"get"))=>{
                let key=integer(name).unwrap_or_default();
                if name.starts_with("has"){data.contains_key(key).into()}
                else if name.starts_with("get"){
                    let n=if key=="minecraft:enchantable"{data.compound(key).and_then(|v|v.int("value"))}else{data.int(key)};
                    Int(n.unwrap_or_default())
                }
                else{
                    let tag=if first()?==Null{None}else{
                        let n=self.adapt(first()?,"I")?.int()?;
                        if n<0||key=="minecraft:max_stack_size"&&!(1..=99).contains(&n)||matches!(key,"minecraft:max_damage"|"minecraft:enchantable")&&n==0{return Err(invalid("invalid item property"));}
                        if key=="minecraft:enchantable"{
                            let mut enchantable=Compound::new();
                            enchantable.insert("value".into(),Tag::Int(n));
                            Some(Tag::Compound(enchantable))
                        }else{Some(Tag::Int(n))}
                    };
                    set_tag(&mut data,key,tag);
                    save=true;
                    Null
                }
            }
            "getAttributeModifiers"|"setAttributeModifiers"|"addAttributeModifier"|"removeAttributeModifier"|"hasAttributeModifiers"=>return self.meta_modifiers(m,this,args,&mut data).map(Some),
            "getItemFlags"|"addItemFlags"|"removeItemFlags"|"hasItemFlag"|"isHideTooltip"|"setHideTooltip"=>return self.item_flags(m,this,args,&mut data).map(Some),
            "getBlockState"|"setBlockState"|"hasBlockState" if self.vm.heap.class(this)?==BLOCK_META=>return self.item_block_state(m,this,args,&mut data).map(Some),
            "hasTrim"|"getTrim"|"setTrim" if matches!(self.vm.heap.class(this)?,ARMOR_META|LEATHER_META)=>match m.name{
                "hasTrim"=>data.contains_key(super::trim::KEY).into(),
                "getTrim"=>match data.get(super::trim::KEY).cloned(){
                    Some(tag)=>self.armor_trim_value(&tag)?,
                    None=>Null,
                },
                _=>{
                    let tag=if first()?==Null{None}else{Some(self.armor_trim_tag(first()?)?)};
                    set_tag(&mut data,super::trim::KEY,tag);
                    save=true;
                    Null
                }
            },
            "getColor"|"setColor" if self.vm.heap.class(this)?==LEATHER_META=>{
                if m.name=="getColor"{
                    self.color(data.int("minecraft:dyed_color").unwrap_or(DEFAULT_LEATHER)|!0xffffff)?
                }else{
                    let tag=if first()?==Null{None}else{Some(Tag::Int(self.field(first()?,"value").int()?&0xffffff))};
                    set_tag(&mut data,"minecraft:dyed_color",tag);
                    save=true;
                    Null
                }
            }
            "hasMapId"|"hasMapView" if self.vm.heap.class(this)?==MAP_META=>data.int(MAP_ID).is_some().into(),
            "getMapId" if self.vm.heap.class(this)?==MAP_META=>Int(data.int(MAP_ID).unwrap_or(-1)),
            "getMapView" if self.vm.heap.class(this)?==MAP_META=>match data.int(MAP_ID){
                Some(id)=>self.map_view_value(id)?,
                None=>Null,
            },
            "setMapId"|"setMapView" if self.vm.heap.class(this)?==MAP_META=>{
                let id=if m.name=="setMapId"{Some(first()?.int()?)}else if first()?==Null{None}else{Some(self.field(first()?,"id").int()?)};
                set_tag(&mut data,MAP_ID,id.map(Tag::Int));
                save=true;
                Null
            }
            "hasColor" if self.vm.heap.class(this)?==MAP_META=>data.int(MAP_COLOR).is_some().into(),
            "getColor" if self.vm.heap.class(this)?==MAP_META=>match data.int(MAP_COLOR){
                Some(color)=>self.color(color|!0xffffff)?,
                None=>Null,
            },
            "setColor" if self.vm.heap.class(this)?==MAP_META=>{
                let tag=if first()?==Null{None}else{Some(Tag::Int(self.field(first()?,"value").int()?&0xffffff))};
                set_tag(&mut data,MAP_COLOR,tag);
                save=true;
                Null
            }
            "isScaling" if self.vm.heap.class(this)?==MAP_META=>(data.string(MAP_PROCESSING)==Some("scale")).into(),
            "setScaling" if self.vm.heap.class(this)?==MAP_META=>{
                set_tag(&mut data,MAP_PROCESSING,first()?.truth().then(||Tag::String("scale".into())));
                save=true;
                Null
            }
            "hasLocalizedName"=>false.into(),
            "getLocalizedName"=>self.string("")?,
            "setLocalizedName"=>Null,
            "isFireResistant"=>(data.compound(DAMAGE_RESISTANT).and_then(|c|c.string("types"))==Some(FIRE)).into(),
            "setFireResistant"=>{
                let resistant=first()?.truth().then(||{
                    let mut types=Compound::new();
                    types.insert("types".into(),Tag::String(FIRE.into()));
                    Tag::Compound(types)
                });
                set_tag(&mut data,DAMAGE_RESISTANT,resistant);
                save=true;
                Null
            }
            _ if self.vm.heap.class(this)?==BOOK_META
                &&let Some((value,changed))=self.book_meta(m,args,&mut data,self.item_data(this)?.kind=="minecraft:written_book")?=>{
                save=changed;
                value
            }
            _ if super::meta_extra::is_extra(self.vm.heap.class(this)?)
                && let Some(value)=self.extra_meta(m,this,args,&mut data)?=>return Ok(Some(value)),
            _ if self.vm.heap.class(this)?==POTION_META&&let Some(value)=self.potion_meta(m,this,args,&mut data)?=>return Ok(Some(value)),
            _ if self.vm.heap.class(this)?==SKULL_META&&let Some(value)=self.skull_meta(m,this,args,&mut data)?=>return Ok(Some(value)),
            _ if self.vm.heap.class(this)?==BANNER_META&&banner::pattern_method(m.name)=>return self.banner(m,this,args),
            _ if matches!(self.vm.heap.class(this)?,firework::ROCKET|firework::STAR)
                && let Some(value)=self.firework_meta(m,this,args,&mut data)?=>return Ok(Some(value)),
            _=>return self.item_enchantments(m,this,args,&mut data),
        };
        if save{self.set_item_data(this,&data)?;}
        Ok(Some(value))
    }

    fn item_enchantments(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Option<Value>>{
        use Value::{Int,Null};
        let component=if m.name.contains("Stored"){"minecraft:stored_enchantments"}else{"minecraft:enchantments"};
        let mut entries=data.compound(component).cloned().unwrap_or_default();
        match m.name{
            "hasEnchants"|"hasStoredEnchants"=>return Ok(Some((!entries.is_empty()).into())),
            "getEnchants"|"getStoredEnchants"|"getEnchantments"=>return self.enchantment_levels_map(&entries).map(Some),
            "removeEnchantments"=>{
                data.remove(component);
                self.set_item_data(this,data)?;
                return Ok(Some(Null));
            }
            "addEnchant"|"addStoredEnchant"|"addEnchantment"|"addUnsafeEnchantment"|"hasEnchant"|"hasStoredEnchant"|"containsEnchantment"|"getEnchantLevel"|"getEnchantmentLevel"|"getStoredEnchantLevel"|"removeEnchant"|"removeStoredEnchant"|"removeEnchantment"=>(),
            _=>return Ok(None),
        }
        let name=self.text(self.field(arg(args,0)?,"registryKey"))?.to_owned();
        let old=entries.int(&name).unwrap_or_default();
        let new=if m.name.starts_with("add"){
            let n=arg(args,1)?.int()?;
            let unsafe_level=m.name=="addUnsafeEnchantment"||args.get(2).is_some_and(|ignore|ignore.truth());
            if !unsafe_level{
                let max=calcite_data::enchantment_rules(self.enchantment_id(arg(args,0)?)?).max_level;
                if !(1..=max).contains(&n){
                    if m.name=="addEnchantment"{return Err(invalid(format!("Enchantment level is either too low or too high (given {n}, bounds are 1 to {max})")));}
                    return Ok(Some(false.into()));
                }
            }
            let n=n.min(255);
            if n>0{entries.insert(name,Tag::Int(n));}else{entries.remove(&name);}
            n.max(0)
        }else if m.name.starts_with("remove"){entries.remove(&name);0}
        else if m.name.starts_with("get"){return Ok(Some(Int(old)));}
        else{return Ok(Some((old>0).into()));};
        set_tag(data,component,(!entries.is_empty()).then_some(Tag::Compound(entries)));
        self.set_item_data(this,data)?;
        Ok(Some(match m.result(){"I"=>Int(old),"Z"=>(new!=old).into(),_=>Null}))
    }
}
