use super::inventory::{material_id,MATERIAL};
use super::location::illegal;
use super::PLAYER;
use crate::BlockState;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

const CRAFT: &str = "org/bukkit/craftbukkit/block/data/CraftBlockData";
pub(super) const BLOCK_DATA:&str="org/bukkit/block/data/BlockData";
const DRIPSTONE:&str="org/bukkit/block/data/type/PointedDripstone";
pub(super) const THICKNESS:&str="org/bukkit/block/data/type/PointedDripstone$Thickness";
pub(super) const HALF:&str="org/bukkit/block/data/Bisected$Half";
const LIGHTABLE:&str="org/bukkit/block/data/Lightable";

const WALL_SIGN:&str="org/bukkit/block/data/type/WallSign";
const SIGN:&str="org/bukkit/block/data/type/Sign";
const WALL_HANGING:&str="org/bukkit/block/data/type/WallHangingSign";
const HANGING:&str="org/bukkit/block/data/type/HangingSign";
const ROTATABLE:&str="org/bukkit/block/data/Rotatable";
const LEGACY_DIRECTIONAL: &str = "org/bukkit/material/Directional";
const MATERIAL_DATA: &str = "org/bukkit/material/MaterialData";
const LIT_DIRECTIONAL: &str = "org/bukkit/craftbukkit/block/data/CraftLitDirectional";
const POWERABLE:&str="org/bukkit/block/data/Powerable";
const POWERED_DIRECTIONAL:&str="org/bukkit/craftbukkit/block/data/CraftPoweredDirectional";
const DIRECTIONAL:&str="org/bukkit/block/data/Directional";
const WATERLOGGED:&str="org/bukkit/block/data/Waterlogged";
const ATTACHABLE:&str="org/bukkit/block/data/Attachable";
const BLOCK_TYPE:&str="org/bukkit/block/BlockType";
const FACE:&str=super::worlds::FACE;
const ROTATIONS:[&str;16]=["SOUTH","SOUTH_SOUTH_WEST","SOUTH_WEST","WEST_SOUTH_WEST","WEST","WEST_NORTH_WEST","NORTH_WEST","NORTH_NORTH_WEST","NORTH","NORTH_NORTH_EAST","NORTH_EAST","EAST_NORTH_EAST","EAST","EAST_SOUTH_EAST","SOUTH_EAST","SOUTH_SOUTH_EAST"];

pub(super) fn native(name:&str)->bool{
    matches!(name,CRAFT|DRIPSTONE|BLOCK_DATA|LIGHTABLE|WALL_SIGN|SIGN|WALL_HANGING|HANGING|DIRECTIONAL|ROTATABLE|WATERLOGGED|ATTACHABLE|POWERABLE|POWERED_DIRECTIONAL|LIT_DIRECTIONAL|LEGACY_DIRECTIONAL|MATERIAL_DATA)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        BLOCK_DATA|CRAFT=>native(name),
        MATERIAL_DATA => native(name),
        DIRECTIONAL | LEGACY_DIRECTIONAL => matches!(name,DIRECTIONAL|WALL_SIGN|WALL_HANGING|POWERED_DIRECTIONAL|LIT_DIRECTIONAL),
        LIGHTABLE => name == LIT_DIRECTIONAL,
        POWERABLE=>name==POWERED_DIRECTIONAL,
        ROTATABLE=>matches!(name,SIGN|HANGING),
        WATERLOGGED=>matches!(name,DRIPSTONE|WALL_SIGN|WALL_HANGING|SIGN|HANGING),
        ATTACHABLE=>name==HANGING,
        _=>false
    }
}

fn class(state:&BlockState)->&'static str{
    let kind=state.kind;
    let has = |key: &str| state.properties.iter().any(|(k, _)| *k == key);
    if has("powered") { return if has("facing") { POWERED_DIRECTIONAL } else { POWERABLE }; }
    if has("lit") && has("facing") { return LIT_DIRECTIONAL; }
    if kind=="minecraft:pointed_dripstone"{return DRIPSTONE;}
    if kind.ends_with("_wall_hanging_sign"){return WALL_HANGING;}
    if kind.ends_with("_hanging_sign"){return HANGING;}
    if kind.ends_with("_wall_sign"){return WALL_SIGN;}
    if kind.ends_with("_sign"){return SIGN;}
    for (key,interface) in [("lit",LIGHTABLE),("facing",DIRECTIONAL),("rotation",ROTATABLE),("waterlogged",WATERLOGGED),("attached",ATTACHABLE)]{
        if state.properties.iter().any(|(k,_)|*k==key){return interface;}
    }
    CRAFT
}

pub(super) fn rotation(state:&BlockState)->Result<usize>{
    for &(name,value) in &state.properties{
        let index=match name{
            "rotation"=>value.parse::<usize>().ok().filter(|&n|n<16),
            "facing"=>ROTATIONS.iter().position(|key|key.eq_ignore_ascii_case(value)),
            _=>None
        };
        if let Some(index)=index{return Ok(index);}
    }
    Err(illegal("block has no horizontal orientation"))
}

fn encode(kind:&str,properties:&[(&str,&str)])->String{
    if properties.is_empty(){return kind.to_owned();}
    let parts=properties.iter().map(|(key,value)|format!("{key}={value}")).collect::<Vec<_>>();
    format!("{kind}[{}]",parts.join(","))
}

impl Execution<'_>{
    pub(super) fn resolve_block(&self,text:&str)->Result<BlockState>{
        self.server()?.resolve_block(text).ok_or_else(||illegal(&format!("invalid block data: {:.192}",text)))
    }

    pub(super) fn vanilla_block_data(&mut self,state:calcite_data::BlockState)->Result<Value>{
        let block=state.block();
        let properties=block.properties().filter_map(|property|state.value(property).map(|index|format!("{}={}",property.name(),property.values()[index]))).collect::<Vec<_>>();
        let text=if properties.is_empty(){block.name().to_owned()}else{format!("{}[{}]",block.name(),properties.join(","))};
        let resolved=self.resolve_block(&text)?;
        self.block_data(resolved)
    }

    pub(super) fn block_data(&mut self,state:BlockState)->Result<Value>{
        let class=class(&state);
        let data=self.new_object(class)?;
        self.update_block_data(data,state)?;
        Ok(data)
    }

    fn update_block_data(&mut self,data:Value,state:BlockState)->Result<()>{
        let name=encode(state.kind,&state.properties);
        self.vm.heap.reserve(name.len())?;
        self.object_mut(data)?.data=Data::Text(name);
        self.put(data,"state",Value::Int(i32::from(state.id)))?;
        self.put(data,"light",Value::Int(i32::from(state.light)))?;
        self.put(data,"occluding",state.occluding.into())?;
        self.put(data,"solid",state.solid.into())
    }

    pub(super) fn state_id(&self,item:Value)->Result<u16>{
        if self.vm.heap.class(item)?==MATERIAL{
            return Ok(self.resolve_block(&material_id(self.text(item)?))?.id);
        }
        let id=self.field(item,"state").int()?;
        u16::try_from(id).map_err(|_|illegal("invalid block state"))
    }

    fn block_property(&mut self,this:Value,name:&str,value:Option<&str>)->Result<Value>{
        let mut state=self.resolve_block(self.text(this)?)?;
        let slot=state.properties.iter().position(|&(key,_)|key==name).ok_or_else(||illegal("unknown block property"))?;
        if let Some(new_value)=value{
            let mut props=state.properties.iter().map(|&(k,v)|(k,v)).collect::<Vec<_>>();
            props[slot].1=new_value;
            let next=self.resolve_block(&encode(state.kind,&props))?;
            self.update_block_data(this,next)?;
            Ok(Value::Null)
        }else{
            let value=state.properties.swap_remove(slot).1;
            Ok((value=="true").into())
        }
    }

    pub(super) fn block_data_api(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        if native(class){
            let result=match m.name{
                "fromData"|"createData" if m.class==CRAFT&&this==Null=>{
                    let state=u16::try_from(self.field(first()?,"state").int()?).ok().and_then(calcite_data::BlockState::from_id).ok_or_else(||illegal("invalid block state"))?;
                    self.vanilla_block_data(state)?
                }
                "getState"=>{
                    let id=self.state_id(this)?;
                    self.native_state(calcite_data::BlockState::from_id(id).ok_or_else(||illegal("invalid block state"))?)?
                }
                "getMaterial" | "getItemType"=>{let state=self.resolve_block(self.text(this)?)?;self.material(state.kind)?}
                "getAsString"=>self.string(self.text(this)?.to_owned())?,
                "createBlockState"=>self.unplaced_snapshot(this)?,
                "getSoundGroup"=>{let id=self.state_id(this)?;self.sound_group(id)?}
                "getLightEmission"=>self.field(this,"light"),
                "getMapColor"=>{
                    let state=calcite_data::BlockState::from_id(self.state_id(this)?).ok_or_else(||illegal("invalid block state"))?;
                    let rgb=super::registry::blocks::map_base_color(state.map_color().into()).unwrap_or_default();
                    self.color(rgb|!0xffffff)?
                }
                "isOccluding"=>self.field(this,"occluding"),
                "isSolid"=>self.field(this,"solid"),
                "matches"=>(self.text(this)?==self.text(first()?)?).into(),
                "clone"=>self.copy_object(this,&class.to_owned())?,
                "setLit"|"isLit"|"setWaterlogged"|"isWaterlogged"|"setAttached"|"isAttached"|"setPowered"|"isPowered"=>{
                    let key=if m.name.ends_with("Lit"){"lit"}else if m.name.ends_with("Attached"){"attached"}else if m.name.ends_with("Powered"){"powered"}else{"waterlogged"};
                    let value=args.first().map(|v|if v.truth(){"true"}else{"false"});
                    self.block_property(this,key,value)?
                }
                "getFacing"|"getVerticalDirection"|"getThickness"=>{
                    let (key,ty)=match m.name{
                        "getThickness"=>("thickness",THICKNESS),
                        "getVerticalDirection"=>("vertical_direction",FACE),
                        _=>("facing",FACE),
                    };
                    let state=self.resolve_block(self.text(this)?)?;
                    let (_,name)=state.properties.iter().find(|(k,_)|*k==key).ok_or_else(||illegal("missing block property"))?;
                    self.enum_value(ty,&name.to_ascii_uppercase())?
                }
                "getFaces"=>{
                    let state=self.resolve_block(self.text(this)?)?;
                    let property=calcite_data::Block::from_name(state.kind).and_then(|b|b.property("facing")).ok_or_else(||illegal("block has no facing property"))?;
                    let faces=property.values().iter().map(|s|self.enum_value(FACE,&s.to_ascii_uppercase())).collect::<Result<_>>()?;
                    self.set(faces)?
                }
                "setFacing"|"setFacingDirection"|"setVerticalDirection"|"setThickness"=>{
                    let key=match m.name{
                        "setThickness"=>"thickness",
                        "setVerticalDirection"=>"vertical_direction",
                        _=>"facing",
                    };
                    let name=self.text(first()?)?.to_ascii_lowercase();
                    self.block_property(this,key,Some(&name))?
                }
                "getHalf"=>{
                    let state=self.resolve_block(self.text(this)?)?;
                    let (_,name)=state.properties.iter().find(|(k,_)|*k=="half").ok_or_else(||illegal("missing block property"))?;
                    self.enum_value(HALF,if matches!(*name,"top"|"upper"){"TOP"}else{"BOTTOM"})?
                }
                "setHalf"=>{
                    let top=self.text(first()?)?=="TOP";
                    let state=self.resolve_block(self.text(this)?)?;
                    let upper=calcite_data::Block::from_name(state.kind).and_then(|b|b.property("half")).is_some_and(|p|p.values().iter().any(|v|*v=="upper"));
                    let value=match (upper,top){(true,true)=>"upper",(true,false)=>"lower",(false,true)=>"top",(false,false)=>"bottom"};
                    self.block_property(this,"half",Some(value))?
                }
                "getRotation"=>{
                    let n=rotation(&self.resolve_block(self.text(this)?)?)?;
                    self.enum_value(FACE,ROTATIONS[n])?
                }
                "setRotation"=>{
                    let name=self.text(first()?)?;
                    let n=ROTATIONS.iter().position(|key|*key==name).ok_or_else(||illegal("not a horizontal face"))?;
                    self.block_property(this,"rotation",Some(&n.to_string()))?
                }
                _=>return Ok(None)
            };
            return Ok(Some(result));
        }
        let result=match (class,m.name){
            (_,"createBlockData") if server||matches!(class,MATERIAL|BLOCK_TYPE)=>{
                let (definition,extra)=if matches!(class,MATERIAL|BLOCK_TYPE){
                    (material_id(self.text(this)?),args.first().copied())
                }else if self.vm.heap.class(first()?)?==MATERIAL{
                    (material_id(self.text(first()?)?),args.get(1).copied())
                }else{(self.text(first()?)?.to_owned(),None)};
                let mut full=definition;
                let mut consumer=Null;
                if let Some(extra)=extra&&extra!=Null{
                    if self.vm.heap.class(extra)?=="java/lang/String"{full.push_str(self.text(extra)?);}
                    else{consumer=extra;}
                }
                let data=self.block_data(self.resolve_block(&full)?)?;
                if consumer!=Null{self.virtual_call(consumer,"accept","(Ljava/lang/Object;)V",&[data])?;}
                data
            }
            (MATERIAL,"isSolid"|"isOccluding"|"isTransparent")=>{
                let block=self.server()?.resolve_block(&material_id(self.text(this)?));
                match m.name{
                    "isSolid"=>block.is_some_and(|b|b.solid).into(),
                    "isOccluding"=>block.is_some_and(|b|b.occluding).into(),
                    _=>block.is_some_and(|b|!b.occluding).into()
                }
            }
            (MATERIAL,"isFlammable"|"isBurnable"|"hasGravity"|"getHardness"|"getBlastResistance"|"getSlipperiness")=>{
                let spec=self.server()?.block_spec(&material_id(self.text(this)?));
                match (m.name,spec){
                    ("isFlammable",spec)=>spec.is_some_and(|s|s.flammable).into(),
                    ("isBurnable",spec)=>spec.is_some_and(|s|s.burnable).into(),
                    ("hasGravity",spec)=>spec.is_some_and(|s|s.gravity).into(),
                    (_,None)=>return Err(illegal("The Material is not a block!")),
                    ("getHardness",Some(spec))=>Value::Float(spec.hardness),
                    ("getBlastResistance",Some(spec))=>Value::Float(spec.resistance),
                    (_,Some(spec))=>Value::Float(spec.friction)
                }
            }
            (MATERIAL,"isCollidable"|"isInteractable")=>{
                let Some(block)=calcite_data::Block::from_name(&material_id(self.text(this)?)) else{return Ok(Some(false.into()))};
                let state=block.default_state();
                if m.name=="isCollidable"{
                    (!state.is_air()&&(state.has_dynamic_shape()||!calcite_physics::state_collision_shape(state).is_empty())).into()
                }else{
                    (block.use_rule()!=calcite_data::UseRule::Pass||block.use_item_rule()!=calcite_data::UseItemRule::TryEmptyHand
                        ||block.cauldron()!=calcite_data::CauldronKind::None).into()
                }
            }
            (MATERIAL,"getEquipmentSlot")=>{
                let key=material_id(self.text(this)?);
                let item=calcite_data::entry_id("minecraft:item",&key).filter(|&id|id!=0||key=="minecraft:air")
                    .ok_or_else(||illegal("The Material is not an item!"))?;
                let stack=calcite_items::ItemStack::new(item,1,Default::default());
                let slot=match stack.equippable().map(|equippable|equippable.slot){
                    Some(calcite_items::EquipmentSlot::OffHand)=>"OFF_HAND",
                    Some(calcite_items::EquipmentSlot::Feet)=>"FEET",
                    Some(calcite_items::EquipmentSlot::Legs)=>"LEGS",
                    Some(calcite_items::EquipmentSlot::Chest)=>"CHEST",
                    Some(calcite_items::EquipmentSlot::Head)=>"HEAD",
                    Some(calcite_items::EquipmentSlot::Body)=>"BODY",
                    Some(calcite_items::EquipmentSlot::Saddle)=>"SADDLE",
                    _=>"HAND",
                };
                self.enum_value(super::enums::SLOT,slot)?
            }
            (PLAYER,"sendBlockChange")=>{
                let loc=self.location(first()?)?;
                let state=self.state_id(arg(args,1)?)?;
                self.charge(128)?;
                self.server()?.send_block_change(self.id(this)?,loc,state);
                Null
            }
            (PLAYER,"sendMultiBlockChange")=>{
                let id=self.id(this)?;
                for (loc,block) in self.pairs(first()?)?.to_vec(){
                    self.charge(128)?;
                    let location=self.location(loc)?;
                    self.server()?.send_block_change(id,location,self.state_id(block)?);
                }
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
