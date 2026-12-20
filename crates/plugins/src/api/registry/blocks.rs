use calcite_data::{Block,BlockState};

use super::super::{enums,worlds};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value,reference_type};

pub(in crate::api) const CHUNK:&str="net/minecraft/world/level/chunk/LevelChunk";
pub(in crate::api) const SECTION:&str="net/minecraft/world/level/chunk/LevelChunkSection";
const MAPPER:&str="net/minecraft/core/IdMapper";
const BLOCKS:&str="net/minecraft/world/level/block/Blocks";
pub(in crate::api) const BLOCK:&str="net/minecraft/world/level/block/Block";
const COLORS:&str="net/minecraft/world/level/block/ColorCollection";
pub(in crate::api) const STATE:&str="net/minecraft/world/level/block/state/BlockState";
const BASE:&str="net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase";
const HOLDER:&str="net/minecraft/world/level/block/state/StateHolder";
const DEFINITION:&str="net/minecraft/world/level/block/state/StateDefinition";
const PROPERTY:&str="net/minecraft/world/level/block/state/properties/Property";
const INTEGER:&str="net/minecraft/world/level/block/state/properties/IntegerProperty";
const BOOLEAN:&str="net/minecraft/world/level/block/state/properties/BooleanProperty";
const ENUM:&str="net/minecraft/world/level/block/state/properties/EnumProperty";
const PROPERTIES:&str="net/minecraft/world/level/block/state/properties/";
const DYE:&str="net/minecraft/world/item/DyeColor";
const DIRECTION:&str="net/minecraft/core/Direction";
const BED_PART:&str="net/minecraft/world/level/block/state/properties/BedPart";

pub(in crate::api) fn native(name:&str)->bool{
    matches!(name,MAP_COLOR|CHUNK|SECTION|MAPPER|BLOCKS|BLOCK|COLORS|STATE|BASE|HOLDER|PROPERTY|DEFINITION)
        ||name.starts_with(PROPERTIES)&&name.ends_with("Property")
}

pub(in crate::api) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(MAPPER,"java/lang/Iterable"|"net/minecraft/core/IdMap")|(STATE,BASE|HOLDER)|(BASE,HOLDER))
        ||name.starts_with(PROPERTIES)&&name.ends_with("Property")&&target==PROPERTY
}

fn color_name(method:&str)->String{
    let mut color=String::new();
    for c in method.chars(){
        if c.is_ascii_uppercase(){color.push('_');}
        color.push(c.to_ascii_lowercase());
    }
    color
}

impl Execution<'_>{
    pub(in crate::api) fn block_constant(&mut self,m:Member<'_>)->Result<Option<Value>>{
        let Some(ty)=reference_type(m.descriptor)else{return Ok(None);};
        let name=m.name.to_ascii_lowercase();
        if m.class==MAP_COLOR&&ty==MAP_COLOR&&let Some(id)=PALETTE.iter().position(|(name,_)|*name==m.name){
            return self.map_color(id).map(Some);
        }
        if m.class==BLOCK&&m.name=="BLOCK_STATE_REGISTRY"&&ty==MAPPER{
            return self.named(MAPPER,m.name).map(Some);
        }
        if m.class==BLOCKS{
            if ty==COLORS&&Block::from_name(&format!("minecraft:white_{name}")).is_some(){
                return self.named(COLORS,&name).map(Some);
            }
            let key=format!("minecraft:{name}");
            if Block::from_name(&key).is_some(){return self.named(BLOCK,&key).map(Some);}
        }
        if m.class.starts_with("net/minecraft/world/level/block/")&&ty.starts_with(PROPERTIES)&&ty.ends_with("Property"){
            let key=match name.as_str(){
                "horizontal_facing"|"facing_hopper"|"vertical_direction"=>"facing",
                "bed_part"=>"part",
                "double_block_half"|"half"=>"half",
                _=>name.trim_end_matches(|c:char|c.is_ascii_digit()||c=='_'),
            };
            return self.named(ty,key).map(Some);
        }
        Ok(None)
    }

    pub(in crate::api) fn native_state_at(&mut self,world:usize,pos:[i32;3])->Result<Value>{
        let state=self.visible_block(world,pos)?.and_then(|block|BlockState::from_id(block.id))
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid block state"))?;
        self.native_state(state)
    }

    pub(in crate::api) fn native_state(&mut self,state:BlockState)->Result<Value>{
        let object=self.named(STATE,&state.id().to_string())?;
        self.put(object,"state",Value::Int(i32::from(state.id())))?;
        Ok(object)
    }

    fn state_property(&mut self,property:calcite_data::Property)->Result<Value>{
        let values=property.values();
        let class=if values.iter().all(|v|matches!(*v,"true"|"false")){BOOLEAN}
            else if values.iter().all(|v|v.parse::<i32>().is_ok()){INTEGER}else{ENUM};
        let ty=self.allocate(class,crate::vm::Data::Text(property.name().into()))?;
        let names=values.iter().map(|s|self.string(*s)).collect::<Result<Vec<_>>>()?;
        let names=self.list(names)?;
        self.put(ty,"possible",names)?;
        Ok(ty)
    }

    fn block_property_value(&mut self,name:&str,value:&str)->Result<Value>{
        if matches!(value,"true"|"false"){return self.boxed("java/lang/Boolean",(value=="true").into());}
        if let Ok(n)=value.parse::<i32>(){return self.boxed("java/lang/Integer",Value::Int(n));}
        let class=match name{
            "part"=>BED_PART,
            "facing"=>DIRECTION,
            _=>return Err(Fault::invalid(format!("unsupported property {name}"))),
        };
        self.enum_value(class,&value.to_ascii_uppercase())
    }

    pub(in crate::api) fn native_blocks(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid block state");
        let result=match (m.class,m.name){
            (MAP_COLOR,"byId")=>self.map_color(first()?.int()? as usize)?,
            (worlds::LEVEL,"getChunkIfLoaded")=>{
                let world=self.level_index(this)?;
                let (x,z)=(first()?.int()?,arg(args,1)?.int()?);
                if !self.server()?.has_chunk(world,x,z){return Ok(Some(Value::Null));}
                self.chunk_handle(CHUNK,this,x,z)?
            }
            (CHUNK,"getSections")=>self.chunk_sections(this)?,
            (SECTION,"hasOnlyAir"|"getBlockState")=>{
                let snap=self.snapshot_of(self.field(this,"chunk"));
                let (x,y,z)=(self.field(this,"x").int()?,self.field(this,"y").int()?,self.field(this,"z").int()?);
                if m.name=="hasOnlyAir"{
                    if let Some(snap)=snap{snap.empty(y).into()}
                    else{self.server()?.section_empty(self.level_index(self.field(this,"world"))?,x,y,z).into()}
                }else{
                    let local=|i|->Result<i32>{
                        let n=arg(args,i)?.int()?;
                        if !(0..16).contains(&n){return Err(invalid());}
                        Ok(n)
                    };
                    let (lx,ly,lz)=(local(0)?,local(1)?,local(2)?);
                    if let Some(snap)=snap{
                        let id=snap.block_state_id([lx,(y<<4)+ly,lz]);
                        let state=BlockState::from_id(id).or_else(||BlockState::from_id(0)).ok_or_else(invalid)?;
                        self.native_state(state)?
                    }else{
                        let world=self.level_index(self.field(this,"world"))?;
                        self.native_state_at(world,[(x<<4)+lx,(y<<4)+ly,(z<<4)+lz])?
                    }
                }
            }
            (MAPPER,"<init>")=>{
                self.object_mut(this)?.data=crate::vm::Data::Values(Vec::new());
                Value::Null
            }
            (MAPPER,method) if let Ok(entries)=self.vm.heap.values(this)=>{
                match method{
                    "size"=>Value::Int(entries.iter().filter(|&&v|v!=Value::Null).count() as i32),
                    "iterator"=>self.iterator_of(entries.iter().copied().filter(|&v|v!=Value::Null).collect())?,
                    "getId"=>{
                        let value=first()?;
                        Value::Int(entries.iter().position(|&entry|entry!=Value::Null&&entry==value).map_or(-1,|n|n as i32))
                    }
                    "byId"|"contains"=>{
                        let value=entries.get(first()?.int()? as usize).copied().unwrap_or(Value::Null);
                        if method=="contains"{(value!=Value::Null).into()}else{value}
                    }
                    "add"|"addMapping"=>{
                        let value=first()?;
                        let index=if method=="add"{entries.len()}else{arg(args,1)?.int()? as usize};
                        if index>=1_048_576{return Err(invalid());}
                        let growth=(index+1).saturating_sub(entries.len());
                        self.charge(growth)?;
                        let crate::vm::Data::Values(values)=&mut self.object_mut(this)?.data else{return Err(invalid());};
                        values.resize(values.len()+growth,Value::Null);
                        values[index]=value;
                        Value::Null
                    }
                    _=>return Ok(None),
                }
            }
            (MAPPER,"iterator")=>{
                let states=(0..BlockState::count()).map(|id|{
                    self.native_state(BlockState::from_id(id as u16).ok_or_else(invalid)?)
                }).collect::<Result<Vec<_>>>()?;
                self.iterator_of(states)?
            }
            (MAPPER,"size")=>Value::Int(BlockState::count() as i32),
            (MAPPER,"getId")=>self.state_id(first()?).map_or(Value::Int(-1),|id|Value::Int(id.into())),
            (MAPPER,"byId"|"contains")=>{
                let state=u16::try_from(first()?.int()?).ok().and_then(BlockState::from_id);
                if m.name=="contains"{state.is_some().into()}else if let Some(state)=state{self.native_state(state)?}else{Value::Null}
            }
            (COLORS,method)=>{
                let color=if method=="get"{self.text(first()?)?.to_ascii_lowercase()}else{color_name(method)};
                if !enums::variants(DYE).is_some_and(|names|names.iter().any(|n|n.eq_ignore_ascii_case(&color))){return Ok(None);}
                let name=format!("minecraft:{color}_{}",self.text(this)?);
                if Block::from_name(&name).is_none(){return Err(invalid());}
                self.named(BLOCK,&name)?
            }
            (BLOCK,"defaultBlockState")=>{
                self.native_state(Block::from_name(self.text(this)?).ok_or_else(invalid)?.default_state())?
            }
            (BLOCK,"defaultMapColor")=>{
                let color=Block::from_name(self.text(this)?).ok_or_else(invalid)?.default_state().map_color();
                self.map_color(color as usize)?
            }
            (BLOCK,"getExpDrop")=>{
                let state=self.state_id(first()?)?;
                let index=self.level_index(arg(args,1)?)?;
                let tool=self.item_data(arg(args,3)?)?.clone();
                Value::Int(self.server_mut()?.mining_experience(index,state,&tool).ok_or_else(invalid)?)
            }
            (BLOCK,"getStateDefinition")=>{
                let block=Block::from_name(self.text(this)?).ok_or_else(invalid)?;
                self.named(DEFINITION,block.name())?
            }
            (DEFINITION,method)=>{
                let block=Block::from_name(self.text(this)?).ok_or_else(invalid)?;
                match method{
                    "getOwner"=>self.named(BLOCK,block.name())?,
                    "any"=>self.native_state(block.default_state())?,
                    "getPossibleStates"=>{
                        let first=block.first_state().id();
                        let states=(first..first+block.state_count()).map(|id|self.native_state(BlockState::from_id(id).ok_or_else(invalid)?)).collect::<Result<Vec<_>>>()?;
                        self.allocate("com/google/common/collect/ImmutableList",crate::vm::Data::Values(states))?
                    }
                    "getProperties"=>{
                        let properties=block.properties().map(|p|self.state_property(p)).collect::<Result<Vec<_>>>()?;
                        self.allocate("com/google/common/collect/ImmutableList",crate::vm::Data::Values(properties))?
                    }
                    "getProperty"=>match block.property(self.text(first()?)?){
                        Some(property)=>self.state_property(property)?,
                        None=>Value::Null,
                    },
                    _=>return Ok(None),
                }
            }
            (BLOCK,"getId")=>Value::Int(i32::from(self.state_id(first()?)?)),
            (BLOCK,"stateById")=>{
                let state=u16::try_from(first()?.int()?).ok().and_then(BlockState::from_id)
                    .or_else(||Block::from_name("minecraft:air").map(Block::default_state)).ok_or_else(invalid)?;
                self.native_state(state)?
            }
            (worlds::LEVEL|worlds::ACCESSOR|"net/minecraft/world/level/Level"|"net/minecraft/world/level/BlockGetter","getBlockState")=>{
                let world=self.level_index(this)?;
                let pos=self.position_from(args)?;
                self.native_state_at(world,pos)?
            }
            (STATE|BASE|HOLDER,method)=>{
                let state=BlockState::from_id(self.state_id(this)?).ok_or_else(invalid)?;
                match method{
                    "getBlock"=>self.named(BLOCK,state.block().name())?,
                    "asBlockData"|"createCraftBlockData"=>self.vanilla_block_data(state)?,
                    "getMapColor"=>self.map_color(state.map_color() as usize)?,
                    "getFluidState"=>self.fluid_state_value(state)?,
                    "isSolidRender"=>state.is_solid_render().into(),
                    "hasBlockEntity"=>state.has_block_entity().into(),
                    "isAir"=>matches!(state.block().name(),"minecraft:air"|"minecraft:cave_air"|"minecraft:void_air").into(),
                    "is" if self.vm.heap.class(first()?).ok()==Some(BLOCK)=>(self.text(first()?)?==state.block().name()).into(),
                    "getProperties"=>{
                        let properties=state.block().properties().map(|p|self.state_property(p)).collect::<Result<Vec<_>>>()?;
                        self.list(properties)?
                    }
                    "hasProperty"=>state.block().property(self.text(first()?)?).is_some().into(),
                    "getValue"=>{
                        let prop=state.block().property(self.text(first()?)?).ok_or_else(invalid)?;
                        self.block_property_value(prop.name(),prop.values()[state.value(prop).ok_or_else(invalid)?])?
                    }
                    "setValue"|"trySetValue"=>{
                        let value=arg(args,1)?;
                        let value=if let Ok(text)=self.text(value){text.to_ascii_lowercase()}else{self.describe(value,"")?};
                        let property=self.text(first()?)?;
                        if method=="trySetValue"&&state.block().property(property).is_none(){this}
                        else{self.native_state(state.with_named(property,&value).ok_or_else(invalid)?)?}
                    }
                    _=>return Ok(None),
                }
            }
            (ty,"getName"|"getPossibleValues"|"getValueClass") if ty.starts_with(PROPERTIES)&&ty.ends_with("Property")=>{
                let name=self.text(this)?.to_owned();
                match m.name{
                    "getPossibleValues"=>{
                        let mut values=Vec::new();
                        for key in self.vm.heap.values(self.field(this,"possible"))?.to_vec(){
                            values.push(self.block_property_value(&name,&self.text(key)?.to_owned())?);
                        }
                        self.list(values)?
                    }
                    "getValueClass"=>{
                        let class=match self.vm.heap.class(this)?{INTEGER=>"java/lang/Integer",BOOLEAN=>"java/lang/Boolean",_=>match name.as_str(){"part"=>BED_PART,"facing"=>DIRECTION,_=>"java/lang/Enum"}};
                        self.vm.heap.class_object(self.owner,class)?
                    }
                    _ if args.is_empty()=>self.string(name)?,
                    _=>{let value=self.describe(first()?,"")?;self.string(value.to_ascii_lowercase())?}
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

pub(in crate::api) const MAP_COLOR:&str="net/minecraft/world/level/material/MapColor";
const PALETTE:[(&str,i32);62]=[
    ("NONE",0x000000),
    ("GRASS",0x7fb238),
    ("SAND",0xf7e9a3),
    ("WOOL",0xc7c7c7),
    ("FIRE",0xff0000),
    ("ICE",0xa0a0ff),
    ("METAL",0xa7a7a7),
    ("PLANT",0x007c00),
    ("SNOW",0xffffff),
    ("CLAY",0xa4a8b8),
    ("DIRT",0x976d4d),
    ("STONE",0x707070),
    ("WATER",0x4040ff),
    ("WOOD",0x8f7748),
    ("QUARTZ",0xfffcf5),
    ("COLOR_ORANGE",0xd87f33),
    ("COLOR_MAGENTA",0xb24cd8),
    ("COLOR_LIGHT_BLUE",0x6699d8),
    ("COLOR_YELLOW",0xe5e533),
    ("COLOR_LIGHT_GREEN",0x7fcc19),
    ("COLOR_PINK",0xf27fa5),
    ("COLOR_GRAY",0x4c4c4c),
    ("COLOR_LIGHT_GRAY",0x999999),
    ("COLOR_CYAN",0x4c7f99),
    ("COLOR_PURPLE",0x7f3fb2),
    ("COLOR_BLUE",0x334cb2),
    ("COLOR_BROWN",0x664c33),
    ("COLOR_GREEN",0x667f33),
    ("COLOR_RED",0x993333),
    ("COLOR_BLACK",0x191919),
    ("GOLD",0xfaee4d),
    ("DIAMOND",0x5cdbd5),
    ("LAPIS",0x4a80ff),
    ("EMERALD",0x00d93a),
    ("PODZOL",0x815631),
    ("NETHER",0x700200),
    ("TERRACOTTA_WHITE",0xd1b1a1),
    ("TERRACOTTA_ORANGE",0x9f5224),
    ("TERRACOTTA_MAGENTA",0x95576c),
    ("TERRACOTTA_LIGHT_BLUE",0x706c8a),
    ("TERRACOTTA_YELLOW",0xba8524),
    ("TERRACOTTA_LIGHT_GREEN",0x677535),
    ("TERRACOTTA_PINK",0xa04d4e),
    ("TERRACOTTA_GRAY",0x392923),
    ("TERRACOTTA_LIGHT_GRAY",0x876b62),
    ("TERRACOTTA_CYAN",0x575c5c),
    ("TERRACOTTA_PURPLE",0x7a4958),
    ("TERRACOTTA_BLUE",0x4c3e5c),
    ("TERRACOTTA_BROWN",0x4c3223),
    ("TERRACOTTA_GREEN",0x4c522a),
    ("TERRACOTTA_RED",0x8e3c2e),
    ("TERRACOTTA_BLACK",0x251610),
    ("CRIMSON_NYLIUM",0xbd3031),
    ("CRIMSON_STEM",0x943f61),
    ("CRIMSON_HYPHAE",0x5c191d),
    ("WARPED_NYLIUM",0x167e86),
    ("WARPED_STEM",0x3a8e8c),
    ("WARPED_HYPHAE",0x562c3e),
    ("WARPED_WART_BLOCK",0x14b485),
    ("DEEPSLATE",0x646464),
    ("RAW_IRON",0xd8af93),
    ("GLOW_LICHEN",0x7fa796),
];

pub(in crate::api) fn map_base_color(id:usize)->Option<i32>{
    PALETTE.get(id).map(|&(_,color)|color)
}

impl Execution<'_>{
    fn map_color(&mut self,id:usize)->Result<Value>{
        let (name,color)=PALETTE.get(id).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid map color"))?;
        let object=self.named(MAP_COLOR,name)?;
        self.put(object,&format!("{MAP_COLOR}.id"),Value::Int(id as i32))?;
        self.put(object,&format!("{MAP_COLOR}.col"),Value::Int(*color))?;
        Ok(object)
    }
}
