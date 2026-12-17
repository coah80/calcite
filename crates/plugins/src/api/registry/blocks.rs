use calcite_data::{Block,BlockState};

use super::super::{enums,worlds};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value,reference_type};

const CHUNK:&str="net/minecraft/world/level/chunk/LevelChunk";
const SECTION:&str="net/minecraft/world/level/chunk/LevelChunkSection";
const MAPPER:&str="net/minecraft/core/IdMapper";
const BLOCKS:&str="net/minecraft/world/level/block/Blocks";
pub(in crate::api) const BLOCK:&str="net/minecraft/world/level/block/Block";
const COLORS:&str="net/minecraft/world/level/block/ColorCollection";
const STATE:&str="net/minecraft/world/level/block/state/BlockState";
const BASE:&str="net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase";
const HOLDER:&str="net/minecraft/world/level/block/state/StateHolder";
const PROPERTY:&str="net/minecraft/world/level/block/state/properties/Property";
const INTEGER:&str="net/minecraft/world/level/block/state/properties/IntegerProperty";
const BOOLEAN:&str="net/minecraft/world/level/block/state/properties/BooleanProperty";
const ENUM:&str="net/minecraft/world/level/block/state/properties/EnumProperty";
const PROPERTIES:&str="net/minecraft/world/level/block/state/properties/";
const DYE:&str="net/minecraft/world/item/DyeColor";
const DIRECTION:&str="net/minecraft/core/Direction";
const BED_PART:&str="net/minecraft/world/level/block/state/properties/BedPart";

pub(in crate::api) fn native(name:&str)->bool{
    matches!(name,CHUNK|SECTION|MAPPER|BLOCKS|BLOCK|COLORS|STATE|BASE|HOLDER|PROPERTY)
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

    fn native_state_at(&mut self,world:usize,pos:[i32;3])->Result<Value>{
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
            (worlds::LEVEL,"getChunkIfLoaded")=>{
                let world=self.level_index(this)?;
                let (x,z)=(first()?.int()?,arg(args,1)?.int()?);
                if !self.server()?.has_chunk(world,x,z){return Ok(Some(Value::Null));}
                self.chunk_handle(CHUNK,this,x,z)?
            }
            (CHUNK,"getSections")=>{
                let level=self.field(this,"world");
                let world=self.server()?.world(self.level_index(level)?).ok_or_else(invalid)?;
                let (x,z)=(self.field(this,"x").int()?,self.field(this,"z").int()?);
                let mut sections=Vec::new();
                for i in 0..world.height/16{
                    let section=self.chunk_handle(SECTION,level,x,z)?;
                    self.put(section,"y",Value::Int((world.min_y>>4)+i))?;
                    sections.push(section);
                }
                self.allocate(&format!("[L{SECTION};"),crate::vm::Data::Values(sections))?
            }
            (SECTION,"hasOnlyAir"|"getBlockState")=>{
                let world=self.level_index(self.field(this,"world"))?;
                let (x,y,z)=(self.field(this,"x").int()?,self.field(this,"y").int()?,self.field(this,"z").int()?);
                if m.name=="hasOnlyAir"{
                    self.server()?.section_empty(world,x,y,z).into()
                }else{
                    let local=|i|->Result<i32>{
                        let n=arg(args,i)?.int()?;
                        if !(0..16).contains(&n){return Err(invalid());}
                        Ok(n)
                    };
                    let pos=[(x<<4)+local(0)?,(y<<4)+local(1)?,(z<<4)+local(2)?];
                    self.native_state_at(world,pos)?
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
            (BLOCK,"getExpDrop")=>{
                let state=self.state_id(first()?)?;
                let index=self.level_index(arg(args,1)?)?;
                let tool=self.item_data(arg(args,3)?)?.clone();
                Value::Int(self.server_mut()?.mining_experience(index,state,&tool).ok_or_else(invalid)?)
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
