use calcite_nbt::{Compound,Tag};
use super::native::COMPONENT;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,message_tag};

const LORE:&str="net/minecraft/world/item/component/ItemLore";
const AMPLIFIER:&str="net/minecraft/world/item/component/OminousBottleAmplifier";
const DYED:&str="net/minecraft/world/item/component/DyedItemColor";
const MODEL_DATA:&str="net/minecraft/world/item/component/CustomModelData";
const TOOLTIP:&str="net/minecraft/world/item/component/TooltipDisplay";
const PROFILE:&str="net/minecraft/world/item/component/ResolvableProfile";
const ENCHANTMENTS:&str="net/minecraft/world/item/enchantment/ItemEnchantments";
const MUTABLE:&str="net/minecraft/world/item/enchantment/ItemEnchantments$Mutable";
pub(in crate::api) const RARITY:&str="net/minecraft/world/item/Rarity";
pub(in crate::api) const UNIT:&str="net/minecraft/util/Unit";
const CRAFT_ENCHANTMENT:&str="org/bukkit/craftbukkit/enchantments/CraftEnchantment";
const BUKKIT_ENCHANTMENT:&str="org/bukkit/enchantments/Enchantment";
const COMPONENT_TYPE:&str="net/minecraft/core/component/DataComponentType";
const IDENTIFIER:&str="net/minecraft/resources/Identifier";
const LEVELS:&str="it/unimi/dsi/fastutil/objects/Object2IntLinkedOpenHashMap";

const RECORDS:[(&str,&[&str]);6]=[
    (LORE,&["lines","styledLines"]),
    (DYED,&["rgb"]),
    (AMPLIFIER,&["value"]),
    (MODEL_DATA,&["floats","flags","strings","colors"]),
    (TOOLTIP,&["splitLines","hideTooltip","hiddenComponents"]),
    (PROFILE,&["partialProfile"]),
];

pub(in crate::api) fn native(class:&str)->bool{
    RECORDS.iter().any(|r|r.0==class)||matches!(class,ENCHANTMENTS|MUTABLE|CRAFT_ENCHANTMENT)
}

fn invalid(key:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",format!("invalid value for {key}"))}

fn unit(key:&str)->bool{
    matches!(key,"minecraft:glider"|"minecraft:intangible_projectile"|"minecraft:unbreakable"|"minecraft:waxed"|"minecraft:creative_slot_lock")
}

impl Execution<'_>{
    fn record(&mut self,class:&str,fields:&[(&str,Value)])->Result<Value>{
        let object=self.new_object(class)?;
        for &(name,value) in fields{self.put(object,name,value)?;}
        Ok(object)
    }

    fn tag_list<T>(&mut self,tag:Option<&Tag>,read:impl Fn(&Tag)->Option<T>,mut wrap:impl FnMut(&mut Self,T)->Result<Value>)->Result<Value>{
        let items=match tag{Some(Tag::List(items))=>items.iter().filter_map(read).collect(),_=>Vec::new()};
        let values=items.into_iter().map(|item|wrap(self,item)).collect::<Result<_>>()?;
        self.list(values)
    }

    fn enchantment_levels(&mut self,data:&Compound)->Result<Value>{
        let mut entries=Vec::new();
        for (name,level) in data.iter(){
            let Tag::Int(level)=level else{continue};
            let holder=self.enchantment_holder(name)?;
            entries.push((holder,self.boxed("java/lang/Integer",Value::Int(*level))?));
        }
        self.allocate(LEVELS,Data::Map(entries))
    }

    fn enchantment_holder(&mut self,key:&str)->Result<Value>{
        let enchantment=self.registry_entry(BUKKIT_ENCHANTMENT,key)?;
        self.named_holder("minecraft:enchantment",key,enchantment)
    }

    fn holder_key(&mut self,holder:Value)->Result<String>{
        let key=self.field(holder,"key");
        Ok(self.text(self.field(key,"id"))?.to_owned())
    }

    fn levels_tag(&mut self,levels:Value)->Result<Tag>{
        let mut data=Compound::new();
        for (holder,level) in self.pairs(levels)?.to_vec(){
            let key=self.holder_key(holder)?;
            let level=self.field(level,"value").int()?;
            if level>0{data.insert(key,Tag::Int(level.min(255)));}
        }
        Ok(Tag::Compound(data))
    }

    pub(in crate::api) fn vanilla_value(&mut self,key:&str,tag:&Tag)->Result<Value>{
        let compound=||match tag{Tag::Compound(data)=>Ok(data),_=>Err(invalid(key))};
        Ok(match key{
            "minecraft:custom_name"|"minecraft:item_name"=>self.allocate(COMPONENT,Data::Rich(Box::new(Message::from_tag(tag))))?,
            "minecraft:lore"=>{
                let lines=self.tag_list(Some(tag),|line|Some(Message::from_tag(line)),|exec,line|exec.allocate(COMPONENT,Data::Rich(Box::new(line))))?;
                self.record(LORE,&[("lines",lines),("styledLines",lines)])?
            }
            "minecraft:ominous_bottle_amplifier"=>match tag{Tag::Int(n)=>self.record(AMPLIFIER,&[("value",Value::Int(*n))])?,_=>return Err(invalid(key))},
            "minecraft:dyed_color"=>match tag{
                Tag::Int(rgb)=>self.record(DYED,&[("rgb",Value::Int(*rgb))])?,
                _=>return Err(invalid(key)),
            },
            "minecraft:custom_model_data"=>{
                let data=compound()?;
                let floats=self.tag_list(data.get("floats"),|t|match t{Tag::Float(f)=>Some(*f),_=>None},|exec,f|exec.boxed("java/lang/Float",Value::Float(f)))?;
                let flags=self.tag_list(data.get("flags"),|t|match t{Tag::Byte(b)=>Some(*b!=0),_=>None},|exec,b|exec.boxed("java/lang/Boolean",b.into()))?;
                let strings=self.tag_list(data.get("strings"),|t|match t{Tag::String(s)=>Some(s.to_string()),_=>None},|exec,s|exec.string(s))?;
                let colors=self.tag_list(data.get("colors"),|t|match t{Tag::Int(c)=>Some(*c),_=>None},|exec,c|exec.boxed("java/lang/Integer",Value::Int(c)))?;
                self.record(MODEL_DATA,&[("floats",floats),("flags",flags),("strings",strings),("colors",colors)])?
            }
            "minecraft:tooltip_display"=>{
                let data=compound()?;
                let hidden=self.tag_list(data.get("hidden_components"),|t|match t{Tag::String(s)=>Some(s.to_string()),_=>None},|exec,s|exec.named(COMPONENT_TYPE,&s))?;
                let hidden=self.copy_object(hidden,"java/util/LinkedHashSet")?;
                let split=data.get("split_lines").is_none_or(|t|matches!(t,Tag::Byte(1)));
                let hide=matches!(data.get("hide_tooltip"),Some(Tag::Byte(1)));
                self.record(TOOLTIP,&[("splitLines",split.into()),("hideTooltip",hide.into()),("hiddenComponents",hidden)])?
            }
            "minecraft:enchantments"|"minecraft:stored_enchantments"=>{
                let levels=self.enchantment_levels(compound()?)?;
                self.record(ENCHANTMENTS,&[("levels",levels)])?
            }
            "minecraft:rarity"=>match tag{
                Tag::String(name)=>self.enum_value(RARITY,&name.to_ascii_uppercase())?,
                _=>return Err(invalid(key)),
            },
            _ if unit(key)=>self.enum_value(UNIT,"INSTANCE")?,
            _=>match tag{
                Tag::Byte(b)=>self.boxed("java/lang/Boolean",(*b!=0).into())?,
                Tag::Int(n)=>self.boxed("java/lang/Integer",Value::Int(*n))?,
                Tag::Float(f)=>self.boxed("java/lang/Float",Value::Float(*f))?,
                Tag::String(s) if key=="minecraft:item_model"||key=="minecraft:tooltip_style"=>self.named(IDENTIFIER,s)?,
                _=>return Err(Fault::new("java/lang/UnsupportedOperationException",format!("no vanilla value adapter for {key}"))),
            }
        })
    }

    pub(in crate::api) fn vanilla_tag(&mut self,key:&str,value:Value)->Result<Tag>{
        let items=|exec:&mut Self,name:&str|{let list=exec.field(value,name);exec.iterable_items(list)};
        Ok(match key{
            "minecraft:custom_name"|"minecraft:item_name"=>message_tag(&self.message(value)?),
            "minecraft:lore"=>{
                let lines=items(self,"lines")?;
                if lines.len()>256{return Err(invalid(key));}
                Tag::List(lines.into_iter().map(|line|Ok(message_tag(&self.message(line)?))).collect::<Result<_>>()?)
            }
            "minecraft:ominous_bottle_amplifier"=>Tag::Int(self.field(value,"value").int()?),
            "minecraft:profile"=>self.profile_tag(self.field(value,"partialProfile"))?,
            "minecraft:dyed_color"=>Tag::Int(self.field(value,"rgb").int()?&0xffffff),
            "minecraft:custom_model_data"=>{
                let mut data=Compound::new();
                let floats=items(self,"floats")?.into_iter().map(|v|Ok(Tag::Float(self.field(v,"value").float()?))).collect::<Result<Vec<_>>>()?;
                let flags=items(self,"flags")?.into_iter().map(|v|Ok(Tag::Byte(i8::from(self.field(v,"value").truth())))).collect::<Result<Vec<_>>>()?;
                let strings=items(self,"strings")?.into_iter().map(|v|Ok(Tag::String(self.text(v)?.into()))).collect::<Result<Vec<_>>>()?;
                let colors=items(self,"colors")?.into_iter().map(|v|Ok(Tag::Int(self.field(v,"value").int()?))).collect::<Result<Vec<_>>>()?;
                for (name,list) in [("floats",floats),("flags",flags),("strings",strings),("colors",colors)]{
                    if !list.is_empty(){data.insert(name.to_owned(),Tag::List(list));}
                }
                Tag::Compound(data)
            }
            "minecraft:tooltip_display"=>{
                let mut data=Compound::new();
                if !self.field(value,"splitLines").truth(){data.insert("split_lines".to_owned(),Tag::Byte(0));}
                if self.field(value,"hideTooltip").truth(){data.insert("hide_tooltip".to_owned(),Tag::Byte(1));}
                let hidden=items(self,"hiddenComponents")?.into_iter().map(|t|Ok(Tag::String(self.text(t)?.into()))).collect::<Result<Vec<_>>>()?;
                if !hidden.is_empty(){data.insert("hidden_components".to_owned(),Tag::List(hidden));}
                Tag::Compound(data)
            }
            "minecraft:enchantments"|"minecraft:stored_enchantments"=>{
                let levels=self.field(value,"levels");
                self.levels_tag(levels)?
            }
            "minecraft:rarity"=>Tag::String(self.text(value)?.to_ascii_lowercase().into()),
            _ if unit(key)=>Tag::Compound(Compound::new()),
            _=>match self.field(value,"value"){
                Value::Int(n) if self.vm.heap.class(value)?=="java/lang/Boolean"=>Tag::Byte(i8::from(n!=0)),
                Value::Int(n)=>Tag::Int(n),
                Value::Float(f)=>Tag::Float(f),
                _ if self.vm.heap.class(value)?==IDENTIFIER=>Tag::String(self.text(value)?.into()),
                _=>return Err(invalid(key)),
            }
        })
    }

    pub(in crate::api) fn vanilla_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        Ok(match (m.class,m.name){
            (ENCHANTMENTS,"EMPTY")=>{
                let levels=self.allocate(LEVELS,Data::Map(Vec::new()))?;
                Some(self.record(ENCHANTMENTS,&[("levels",levels)])?)
            }
            (LORE,"EMPTY")=>{
                let lines=self.list(Vec::new())?;
                Some(self.record(LORE,&[("lines",lines),("styledLines",lines)])?)
            }
            _=>None,
        })
    }

    pub(in crate::api) fn vanilla_value_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if let Some((class,fields))=RECORDS.iter().find(|r|r.0==m.class){
            return Ok(Some(match m.name{
                "<init>"=>{
                    for (i,name) in fields.iter().enumerate(){
                        let value=args.get(i).copied().or_else(||args.first().copied()).unwrap_or(Null);
                        let value=if self.vm.heap.class(value).is_ok_and(|c|c.ends_with("Set")&&*class==TOOLTIP){self.copy_object(value,"java/util/LinkedHashSet")?}else{value};
                        self.put(this,name,value)?;
                    }
                    Null
                }
                name if fields.contains(&name)=>self.field(this,name),
                "createResolved" if *class==PROFILE=>self.record(PROFILE,&[("partialProfile",first()?)])?,
                "withLineAdded" if *class==LORE=>{
                    let lines=self.iterable_items(self.field(this,"lines"))?.into_iter().chain([first()?]).collect();
                    let lines=self.list(lines)?;
                    self.record(LORE,&[("lines",lines),("styledLines",lines)])?
                }
                "equals"=>{
                    let other=first()?;
                    let same=self.vm.heap.class(other).ok()==Some(class)&&fields.iter().all(|f|self.equal(self.field(this,f),self.field(other,f)));
                    same.into()
                }
                _=>return Ok(None),
            }));
        }
        Ok(Some(match (m.class,m.name){
            (ENCHANTMENTS|MUTABLE,"enchantments"|"keySet"|"entrySet"|"size"|"isEmpty"|"getLevel")=>{
                let levels=self.field(this,"levels");
                match m.name{
                    "enchantments"=>levels,
                    "size"=>Value::Int(self.pairs(levels)?.len() as i32),
                    "isEmpty"=>self.pairs(levels)?.is_empty().into(),
                    "getLevel"=>{
                        let key=self.holder_key(first()?)?;
                        let mut level=0;
                        for (holder,value) in self.pairs(levels)?.to_vec(){
                            if self.holder_key(holder)?==key{level=self.field(value,"value").int()?;}
                        }
                        Value::Int(level)
                    }
                    _=>self.virtual_call(levels,if m.name=="keySet"{"keySet"}else{"object2IntEntrySet"},
                        if m.name=="keySet"{"()Ljava/util/Set;"}else{"()Lit/unimi/dsi/fastutil/objects/ObjectSet;"},&[])?,
                }
            }
            (MUTABLE,"<init>")=>{
                let source=first()?;
                let levels=if source==Null{self.allocate(LEVELS,Data::Map(Vec::new()))?}else{
                    let entries=self.pairs(self.field(source,"levels"))?.to_vec();
                    self.allocate(LEVELS,Data::Map(entries))?
                };
                self.put(this,"levels",levels)?;
                Null
            }
            (MUTABLE,"set"|"upgrade")=>{
                let holder=first()?;
                let level=arg(args,1)?.int()?;
                let key=self.holder_key(holder)?;
                let levels=self.field(this,"levels");
                let mut entries=self.pairs(levels)?.to_vec();
                let mut previous=0;
                for (h,value) in &entries{if self.holder_key(*h)?==key{previous=self.field(*value,"value").int()?;}}
                let mut kept=Vec::with_capacity(entries.len());
                for (h,value) in entries.drain(..){if self.holder_key(h)?!=key{kept.push((h,value));}}
                let level=if m.name=="upgrade"{level.max(previous)}else{level};
                if level>0{kept.push((holder,self.boxed("java/lang/Integer",Value::Int(level.min(255)))?));}
                *self.pairs_mut(levels)? =kept;
                Null
            }
            (MUTABLE,"toImmutable")=>{
                let entries=self.pairs(self.field(this,"levels"))?.to_vec();
                let levels=self.allocate(LEVELS,Data::Map(entries))?;
                self.record(ENCHANTMENTS,&[("levels",levels)])?
            }
            (CRAFT_ENCHANTMENT,"bukkitToMinecraftHolder"|"bukkitToMinecraft")=>{
                let key=self.text(self.field(first()?,"registryKey"))?.to_owned();
                self.enchantment_holder(&key)?
            }
            (CRAFT_ENCHANTMENT,"minecraftHolderToBukkit"|"minecraftToBukkit")=>{
                let key=self.holder_key(first()?)?;
                self.registry_entry(BUKKIT_ENCHANTMENT,&key)?
            }
            _=>return Ok(None),
        }))
    }
}
