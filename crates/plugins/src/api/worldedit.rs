use super::block_data::BLOCK_DATA;
use super::location::illegal;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use calcite_datafix::schema::Ty;
use calcite_nbt::{Compound,Tag};

pub(crate) const ADAPTER:&str="io/calcite/worldedit/CalciteAdapter";
pub(crate) const PUBLIC_NAME:&str="io.calcite.worldedit.CalciteAdapter";
const ACCESS:&str="io/calcite/worldedit/WorldAccess";
const MATERIAL:&str="io/calcite/worldedit/BlockMaterial";
const ADAPTER_API:&str="com/sk89q/worldedit/bukkit/adapter/BukkitImplAdapter";
const FAWE_ADAPTER_API:&str="com/fastasyncworldedit/bukkit/adapter/IBukkitAdapter";
const ACCESS_API:&str="com/sk89q/worldedit/internal/wna/WorldNativeAccess";
const MATERIAL_API:&str="com/sk89q/worldedit/world/registry/BlockMaterial";
const BASE_ITEM:&str="com/sk89q/worldedit/blocks/BaseItemStack";
const BUKKIT:&str="com/sk89q/worldedit/bukkit/BukkitAdapter";
const EFFECT:&str="com/sk89q/worldedit/util/SideEffect";
const BINARY_IO:&str="org/enginehub/linbus/stream/LinBinaryIO";
const ROOT:&str="org/enginehub/linbus/tree/LinRootEntry";
const REFERENCE:&str="com/sk89q/worldedit/util/concurrency/LazyReference";
const DIRECTION:&str="com/sk89q/worldedit/util/Direction";
const FAWE_COMPOUND:&str="com/fastasyncworldedit/core/nbt/FaweCompoundTag";
const LEGACY_COMPOUND:&str="com/sk89q/jnbt/CompoundTag";
const FIXER:&str="io/calcite/worldedit/DataFixer";
const FIXER_API:&str="com/sk89q/worldedit/world/DataFixer";
const FIX_TYPES:&str="com/sk89q/worldedit/world/DataFixer$FixTypes";
const LIN_COMPOUND:&str="org/enginehub/linbus/tree/LinCompoundTag";

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(ADAPTER,ADAPTER_API|FAWE_ADAPTER_API)|(ACCESS,ACCESS_API)|(MATERIAL,MATERIAL_API)|(FIXER,FIXER_API))
}

fn state_tag(text:&str)->Compound{
    let (name,properties)=text.split_once('[').map_or((text,""),|(name,rest)|(name,rest.trim_end_matches(']')));
    let mut state=Compound::new();
    state.insert("Name".into(),Tag::String(name.into()));
    let properties:Compound=properties.split(',').filter_map(|pair|pair.split_once('=')).map(|(key,value)|(key.into(),Tag::String(value.into()))).collect();
    if !properties.is_empty(){state.insert("Properties".into(),Tag::Compound(properties));}
    state
}

fn state_text(state:&Compound)->Option<String>{
    let Some(Tag::String(name))=state.get("Name").or_else(||state.get("id")) else{return None};
    let pairs:Vec<String>=match state.get("Properties").or_else(||state.get("properties")){
        Some(Tag::Compound(properties))=>properties.iter().filter_map(|(key,value)|match value{Tag::String(value)=>Some(format!("{key}={value}")),_=>None}).collect(),
        _=>Vec::new(),
    };
    Some(if pairs.is_empty(){name.clone()}else{format!("{name}[{}]",pairs.join(","))})
}

fn edit_decode(bytes:&[u8])->Result<Compound>{
    Ok(calcite_nbt::read_named(bytes,&mut calcite_nbt::Accounter::with_max_depth(2<<20,64))?)
}

impl Execution<'_>{
    fn edit_enum(&mut self,class:&str,name:&str)->Result<Value>{
        let desc=format!("L{class};");
        self.static_field(Member::new(class,name,&desc),None)
    }

    fn edit_spec(&self,kind:&str)->Result<crate::BlockSpec>{
        let server=self.server()?;
        server.block_spec(kind).or_else(||server.block_spec("minecraft:air")).ok_or_else(||illegal("unknown block"))
    }

    fn edit_properties(&mut self,kind:&str)->Result<Value>{
        let spec=self.edit_spec(kind)?;
        let mut pairs=Vec::with_capacity(spec.properties.len());
        for (key,allowed) in spec.properties {
            let property=if allowed.iter().all(|v|matches!(*v,"true"|"false")) {"BooleanProperty"}
                else if allowed.iter().all(|v|v.parse::<i32>().is_ok()) {"IntegerProperty"}
                else if key=="facing"&&allowed.iter().all(|v|matches!(*v,"up"|"down"|"north"|"south"|"east"|"west")) {"DirectionalProperty"}
                else {"EnumProperty"};
            let mut values=Vec::with_capacity(allowed.len());
            for &raw in allowed {
                values.push(match property {
                    "BooleanProperty"=>self.boxed("java/lang/Boolean",(raw=="true").into())?,
                    "IntegerProperty"=>self.boxed("java/lang/Integer",Value::Int(raw.parse().map_err(|_|illegal("invalid integer property"))?))?,
                    "DirectionalProperty"=>self.edit_enum(DIRECTION,&raw.to_ascii_uppercase())?,
                    _=>self.string(raw)?,
                });
            }
            let class=format!("com/sk89q/worldedit/registry/state/{property}");
            let object=self.new_object(&class)?;
            let name=self.string(key)?;
            let options=self.list(values)?;
            self.invoke(Member::new(&class,"<init>","(Ljava/lang/String;Ljava/util/List;)V"),Some(object),&[name,options],true)?;
            pairs.push((name,object));
        }
        self.allocate("java/util/LinkedHashMap",Data::Map(pairs))
    }

    fn edit_material(&mut self,object:Value,name:&str)->Result<Option<Value>>{
        let spec=self.edit_spec(self.text(object)?)?;
        let state=calcite_data::Block::from_name(self.text(object)?).or_else(||calcite_data::Block::from_name("minecraft:air"))
            .ok_or_else(||illegal("unknown block"))?.default_state();
        let result=match name {
            "isTile"=>state.block_entity_type().is_some().into(),
            "getLightOpacity"=>Value::Int(i32::from(state.light().dampening())),
            "getMapColor"=>Value::Int(super::registry::blocks::map_base_color(state.map_color().into()).unwrap_or_default()),
            "defaultTile"|"getDefaultTile"=>{
                let Some(kind)=state.block_entity_type() else{return Ok(Some(Value::Null));};
                let id=(self.vm.environment.registry)("minecraft:block_entity_type").get(usize::from(kind)).ok_or_else(||illegal("unknown block entity type"))?;
                let mut compound=calcite_nbt::Compound::new();
                compound.insert("id".into(),calcite_nbt::Tag::String((*id).into()));
                let mut bytes=Vec::new();
                if !calcite_nbt::write_named(&compound,&mut bytes).is_empty(){return Err(illegal("invalid block entity data"));}
                let tag=self.edit_compound(bytes)?;
                if name=="defaultTile"{
                    self.invoke(Member::new(FAWE_COMPOUND,"of","(Lorg/enginehub/linbus/tree/LinCompoundTag;)Lcom/fastasyncworldedit/core/nbt/FaweCompoundTag;"),None,&[tag],true)?
                }else{
                    let legacy=self.new_object(LEGACY_COMPOUND)?;
                    self.invoke(Member::new(LEGACY_COMPOUND,"<init>","(Lorg/enginehub/linbus/tree/LinCompoundTag;)V"),Some(legacy),&[tag],true)?;
                    legacy
                }
            }
            "isAir"=>spec.air.into(),
            "isFullCube"=>spec.full_cube.into(),
            "isOpaque"=>spec.opaque.into(),
            "isPowerSource"=>spec.signal.into(),
            "isLiquid"=>spec.liquid.into(),
            "isSolid"=>spec.solid.into(),
            "getHardness"=>Value::Float(spec.hardness),
            "getResistance"=>Value::Float(spec.resistance),
            "getSlipperiness"=>Value::Float(spec.friction),
            "getLightValue"=>Value::Int(i32::from(spec.light)),
            "isFragileWhenPushed"=>spec.break_on_push.into(),
            "isUnpushable"=>spec.immovable.into(),
            "isTicksRandomly"=>spec.random_ticks.into(),
            "isMovementBlocker"=>spec.blocks_motion.into(),
            "isBurnable"=>spec.burnable.into(),
            "isToolRequired"=>spec.requires_tool.into(),
            "isReplacedDuringPlacement"=>spec.replaceable.into(),
            "isTranslucent"=>(!spec.opaque).into(),
            "hasContainer"=>spec.block_entity.into(),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn edit_state_id(&mut self,object:Value)->Result<u16>{
        if self.is_instance(object,BLOCK_DATA)? {return self.state_id(object);}
        if let Value::Int(id)=self.field(object,"calciteStateId"){return Ok(id as u16);}
        let kind=self.virtual_call(object,"getBlockType","()Lcom/sk89q/worldedit/world/block/BlockType;",&[])?;
        let fields=self.field(kind,"calciteProperties");
        let mut definition=if fields==Value::Null {
            let text=self.virtual_call(object,"getAsString","()Ljava/lang/String;",&[])?;
            self.text(text)?.to_owned()
        }else{
            let name=self.virtual_call(kind,"id","()Ljava/lang/String;",&[])?;
            self.text(name)?.to_owned()
        };
        if fields!=Value::Null&&!self.pairs(fields)?.is_empty() {
            definition.push('[');
            for (i,(key,property)) in self.pairs(fields)?.to_vec().into_iter().enumerate(){
                let raw=self.virtual_call(object,"getState","(Lcom/sk89q/worldedit/registry/state/Property;)Ljava/lang/Object;",&[property])?;
                if i>0{definition.push(',');}
                definition.push_str(self.text(key)?);
                definition.push('=');
                definition.push_str(&self.describe(raw,"")?.to_ascii_lowercase());
            }
            definition.push(']');
        }
        let id=self.resolve_block(&definition)?.id;
        self.put(object,"calciteStateId",Value::Int(i32::from(id)))?;
        Ok(id)
    }

    fn edit_read(&mut self,location:Value,full:bool)->Result<Value>{
        let loc=self.location(location)?;
        let pos=loc.position.map(|v|v.floor() as i32);
        let block=self.server_mut()?.block(loc.world,pos).ok_or_else(||illegal("position outside world"))?;
        let data=self.block_data(block)?;
        let desc="(Lorg/bukkit/block/data/BlockData;)Lcom/sk89q/worldedit/world/block/BlockState;";
        let state=self.invoke(Member::new(BUKKIT,"adapt",desc),None,&[data],true)?;
        if !full {return Ok(state);}
        let Some(nbt)=self.server_mut()?.tile_data(loc.world,pos,crate::TileFormat::Full) else{
            return self.virtual_call(state,"toBaseBlock","()Lcom/sk89q/worldedit/world/block/BaseBlock;",&[]);
        };
        let mut bytes=Vec::new();
        if !calcite_nbt::write_named(&nbt,&mut bytes).is_empty(){return Err(illegal("invalid block entity data"));}
        let reference=self.edit_reference(bytes)?;
        self.virtual_call(state,"toBaseBlock","(Lcom/sk89q/worldedit/util/concurrency/LazyReference;)Lcom/sk89q/worldedit/world/block/BaseBlock;",&[reference])
    }


    fn edit_compound(&mut self,bytes:Vec<u8>)->Result<Value>{
        let input=self.allocate("java/io/DataInputStream",Data::Bytes(bytes))?;
        let stream=self.invoke(Member::new(BINARY_IO,"read","(Ljava/io/DataInput;)Lorg/enginehub/linbus/stream/LinStream;"),None,&[input],true)?;
        let entry=self.invoke(Member::new(ROOT,"readFrom","(Lorg/enginehub/linbus/stream/LinStream;)Lorg/enginehub/linbus/tree/LinRootEntry;"),None,&[stream],true)?;
        self.virtual_call(entry,"value","()Lorg/enginehub/linbus/tree/LinCompoundTag;",&[])
    }

    fn edit_reference(&mut self,bytes:Vec<u8>)->Result<Value>{
        let tag=self.edit_compound(bytes)?;
        self.invoke(Member::new(REFERENCE,"computed","(Ljava/lang/Object;)Lcom/sk89q/worldedit/util/concurrency/LazyReference;"),None,&[tag],true)
    }

    fn edit_item(&mut self,stack:Value)->Result<Value>{
        let item=self.item_data(stack)?.clone();
        let material=self.material(&item.kind)?;
        let ty=self.invoke(Member::new(BUKKIT,"asItemType","(Lorg/bukkit/Material;)Lcom/sk89q/worldedit/world/item/ItemType;"),None,&[material],true)?;
        let mut data=item.encoded;
        if data.is_empty(){calcite_nbt::write_named(&calcite_nbt::Compound::new(),&mut data);}
        let reference=self.edit_reference(data)?;
        let base=self.new_object(BASE_ITEM)?;
        let descriptor="(Lcom/sk89q/worldedit/world/item/ItemType;Lcom/sk89q/worldedit/util/concurrency/LazyReference;I)V";
        self.invoke(Member::new(BASE_ITEM,"<init>",descriptor),Some(base),&[ty,reference,Value::Int(item.amount)],true)?;
        Ok(base)
    }

    fn native_edit_item(&mut self,base:Value)->Result<Value>{
        let ty=self.virtual_call(base,"getType","()Lcom/sk89q/worldedit/world/item/ItemType;",&[])?;
        let id=self.virtual_call(ty,"id","()Ljava/lang/String;",&[])?;
        let kind=self.text(id)?.to_owned();
        let amount=self.virtual_call(base,"getAmount","()I",&[])?.int()?;
        let mut item=crate::Item{kind,amount,encoded:Vec::new()};
        if let Some(bytes)=self.edit_nbt(base)?{
            item.set_components(&edit_decode(&bytes)?)?;
        }
        self.item_value(item)
    }

    fn edit_nbt(&mut self,object:Value)->Result<Option<Vec<u8>>>{
        let Some(reference)=self.override_call(object,"getNbtReference","()Lcom/sk89q/worldedit/util/concurrency/LazyReference;",&[])? else{return Ok(None);};
        if reference==Value::Null{return Ok(None);}
        let tag=self.virtual_call(reference,"getValue","()Ljava/lang/Object;",&[])?;
        if tag==Value::Null{return Ok(None);}
        self.edit_bytes(tag).map(Some)
    }

    fn edit_bytes(&mut self,tag:Value)->Result<Vec<u8>>{
        let root=self.new_object(ROOT)?;
        let name=self.string("")?;
        self.invoke(Member::new(ROOT,"<init>","(Ljava/lang/String;Lorg/enginehub/linbus/tree/LinCompoundTag;)V"),Some(root),&[name,tag],true)?;
        let output=self.allocate("java/io/DataOutputStream",Data::Bytes(Vec::new()))?;
        self.invoke(Member::new(BINARY_IO,"write","(Ljava/io/DataOutput;Lorg/enginehub/linbus/stream/LinStreamable;)V"),None,&[output,root],true)?;
        Ok(self.bytes(output)?.to_vec())
    }

    fn edit_fix(&mut self,args:&[Value])->Result<Value>{
        let (kind,original)=(arg(args,0)?,arg(args,1)?);
        let from=if args.len()>2{arg(args,2)?.int()?}else{-1};
        let to=self.vm.environment.data_version;
        let mut ty=None;
        for (name,candidate) in [("BLOCK_STATE",Ty::BlockState),("ITEM_TYPE",Ty::ItemStack),("BLOCK_ENTITY",Ty::BlockEntity),("ENTITY",Ty::Entity),("CHUNK",Ty::Chunk)]{
            if self.static_field(Member::new(FIX_TYPES,name,"Lcom/sk89q/worldedit/world/DataFixer$FixType;"),None)?==kind{ty=Some(candidate);break;}
        }
        let Some(ty)=ty.filter(|_|original!=Value::Null) else{return Ok(original)};
        match ty{
            Ty::BlockState=>{
                let state=state_tag(self.text(original)?);
                match state_text(&calcite_datafix::upgrade_typed(ty,state,from,to)){Some(text)=>self.string(text),None=>Ok(original)}
            }
            Ty::ItemStack=>{
                let mut stack=Compound::new();
                stack.insert("id".into(),Tag::String(self.text(original)?.to_owned()));
                stack.insert("Count".into(),Tag::Byte(1));
                match calcite_datafix::upgrade_typed(ty,stack,from,to).remove("id"){Some(Tag::String(id))=>self.string(id),_=>Ok(original)}
            }
            _=>{
                if self.vm.heap.class(original)?!=LIN_COMPOUND{return Ok(original);}
                let mut data=edit_decode(&self.edit_bytes(original)?)?;
                let fixed=if let Ty::Chunk=ty{
                    data.insert("DataVersion".into(),Tag::Int(from));
                    calcite_datafix::upgrade_chunk_to(data,"minecraft:overworld",None,to)
                }else{calcite_datafix::upgrade_typed(ty,data,from,to)};
                let mut bytes=Vec::new();
                if !calcite_nbt::write_named(&fixed,&mut bytes).is_empty(){return Err(illegal("invalid fixed data"));}
                self.edit_compound(bytes)
            }
        }
    }

    fn edit_effect(&mut self,effects:Value,name:&str)->Result<bool>{
        let effect=self.edit_enum(EFFECT,name)?;
        Ok(self.virtual_call(effects,"shouldApply","(Lcom/sk89q/worldedit/util/SideEffect;)Z",&[effect])?.truth())
    }

    fn edit_position(&mut self,position:Value)->Result<[i32;3]>{
        let mut pos=[0;3];
        for (i,axis) in ["x","y","z"].into_iter().enumerate(){
            pos[i]=self.virtual_call(position,axis,"()I",&[])?.int()?;
        }
        Ok(pos)
    }

    fn edit_change(&mut self,access:Value,args:&[Value],notify:bool)->Result<Value>{
        let level=self.level_index(self.field(access,"world"))?;
        let pos=self.edit_position(arg(args,0)?)?;
        let state=arg(args,1)?;
        let effects=arg(args,2)?;
        let neighbors=self.edit_effect(effects,"NEIGHBORS")?;
        if notify {
            let id=self.edit_state_id(state)?;
            let network=self.edit_effect(effects,"NETWORK")?;
            let validate=self.edit_effect(effects,"VALIDATION")?;
            self.server_mut()?.notify_block(level,pos,id,neighbors,network,validate);
            return Ok(Value::Null);
        }
        let data=self.virtual_call(state,"toImmutableState","()Lcom/sk89q/worldedit/world/block/BlockState;",&[])?;
        let id=self.edit_state_id(data)?;
        let nbt=self.edit_nbt(state)?;
        let server=self.server_mut()?;
        if server.block(level,pos).is_none_or(|block|block.id==id&&nbt.is_none()){return Ok(false.into());}
        Ok(server.set_block(level,pos,id,neighbors,nbt.as_deref()).into())
    }

    fn edit_default(&mut self,this:Value,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        for api in [ADAPTER_API,FAWE_ADAPTER_API]{
            let Some((class,index))=self.vm.classes.resolve(self.module(this),api,Member::new(api,m.name,m.descriptor))? else{continue};
            if class.file.methods[index].access_flags.contains(ristretto_classfile::MethodAccessFlags::ABSTRACT){continue;}
            return self.execute(&class,index,this,args).map(Some);
        }
        Ok(None)
    }

    pub(super) fn worldedit_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (self.vm.heap.class(this)?,m.name) {
            (ADAPTER,"<init>")=>Null,
            (ADAPTER,"adapt") if m.descriptor.starts_with("(Lorg/bukkit/inventory/ItemStack;")=>self.edit_item(first()?)?,
            (ADAPTER,"adapt") if m.descriptor.starts_with("(Lcom/sk89q/worldedit/blocks/BaseItemStack;")=>self.native_edit_item(first()?)?,
            (ADAPTER,"supportsWatchdog")=>false.into(),
            (ADAPTER,"getDataFixer")=>self.named(FIXER,"server")?,
            (FIXER,"fixUp")=>self.edit_fix(args)?,
            (ADAPTER,"initializeRegistries")=>{
                let registries=self.vm.environment.registry;
                if registries("minecraft:block").is_empty() || registries("minecraft:item").is_empty(){
                    return Err(Fault::new("java/lang/IllegalStateException","world registries unavailable"));
                }
                self.put(this,"initialized",true.into())?;
                Null
            }
            (ADAPTER,"getSupportedSideEffects")=>{
                let mut effects=Vec::new();
                for name in ["LIGHTING","NEIGHBORS","UPDATE","NETWORK","VALIDATION"] {effects.push(self.edit_enum(EFFECT,name)?);}
                self.set(effects)?
            }
            (ADAPTER,"getProperties"|"getBlockMaterial"|"getMaterial")=>{
                let kind=if m.descriptor.starts_with("(Lcom/sk89q/worldedit/world/block/BlockState;"){
                    self.virtual_call(first()?,"getBlockType","()Lcom/sk89q/worldedit/world/block/BlockType;",&[])?
                }else{first()?};
                let id=self.virtual_call(kind,"id","()Ljava/lang/String;",&[])?;
                let kind=self.text(id)?.to_owned();
                if m.name=="getProperties"{
                    let properties=self.edit_properties(&kind)?;
                    self.put(first()?,"calciteProperties",properties)?;
                    properties
                }else{self.named(MATERIAL,&kind)?}
            }
            (ADAPTER,"getInternalBlockStateId")=>{
                let id=self.edit_state_id(first()?)?;
                self.boxed("java/util/OptionalInt",Value::Int(i32::from(id)))?
            }
            (ADAPTER,"getRegisteredBiomes")=>{
                let keys=(self.vm.environment.registry)("minecraft:worldgen/biome").iter().map(|key|self.key(key)).collect::<Result<_>>()?;
                self.list(keys)?
            }
            (ADAPTER,"getInternalBiomeId")=>{
                let id=self.virtual_call(first()?,"id","()Ljava/lang/String;",&[])?;
                let index=(self.vm.environment.entry_id)("minecraft:worldgen/biome",self.text(id)?);
                Value::Int(index.map_or(-1,|index|index as i32))
            }
            (ADAPTER,"getBlock"|"getFullBlock")=>self.edit_read(first()?,m.name=="getFullBlock")?,
            (ADAPTER,"clearContainerBlockContents")=>{
                let level=self.level_index(first()?)?;
                let pos=self.edit_position(arg(args,1)?)?;
                self.server_mut()?.clear_container(level,pos).into()
            }
            (ADAPTER,"createWorldNativeAccess")=>{
                self.level_index(first()?)?;
                let access=self.new_object(ACCESS)?;
                self.put(access,"world",first()?)?;
                access
            }
            (ACCESS,"setBlock"|"applySideEffects")=>self.edit_change(this,args,m.name=="applySideEffects")?,
            (ACCESS,"setCurrentSideEffectSet")=>{self.put(this,"effects",first()?)?;Null}
            (MATERIAL,_)=>return self.edit_material(this,m.name),
            (ADAPTER,_)=>return self.edit_default(this,m,args),
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
