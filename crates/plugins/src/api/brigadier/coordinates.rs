use super::{selectors::{FACTORY,RESOLVER},SYNTAX};
use crate::{CoordinateKind,api::location::{VECTOR,LOCATION},java::arg,vm::{Data,Execution,Fault,Member,Result,Value}};

pub(crate) const BLOCK_ARG:&str="net/minecraft/commands/arguments/coordinates/BlockPosArgument";
const FLAT_ARG:&str="net/minecraft/commands/arguments/coordinates/Vec2Argument";
pub(crate) const FINE_ARG:&str="net/minecraft/commands/arguments/coordinates/Vec3Argument";
pub(crate) const UUID_ARG:&str="net/minecraft/commands/arguments/UuidArgument";
const COORDS:&str="net/minecraft/commands/arguments/coordinates/Coordinates";
const BLOCK_RESOLVER:&str="io/papermc/paper/command/brigadier/argument/resolvers/BlockPositionResolver";
const FINE_RESOLVER:&str="io/papermc/paper/command/brigadier/argument/resolvers/FinePositionResolver";
const POSITION:&str="io/papermc/paper/math/Position";
const BLOCK:&str="io/papermc/paper/math/BlockPosition";
const FINE:&str="io/papermc/paper/math/FinePosition";

pub(super) fn native(class:&str)->bool{
    matches!(class,BLOCK_ARG|FLAT_ARG|FINE_ARG|UUID_ARG|COORDS|BLOCK_RESOLVER|FINE_RESOLVER|POSITION|BLOCK|FINE)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    match target{
        "com/mojang/brigadier/arguments/ArgumentType"=>matches!(class,BLOCK_ARG|FLAT_ARG|FINE_ARG|UUID_ARG),
        RESOLVER=>matches!(class,BLOCK_RESOLVER|FINE_RESOLVER),
        POSITION=>matches!(class,BLOCK|FINE|LOCATION|VECTOR),
        FINE=>matches!(class,LOCATION|VECTOR),
        _=>false,
    }
}

fn kind(block:bool,center:bool)->CoordinateKind{
    if block{CoordinateKind::Block}else if center{CoordinateKind::Fine}else{CoordinateKind::Offset}
}

impl Execution<'_>{
    fn parse_coordinates(&mut self,parser:Value,reader:Value)->Result<Value>{
        let block=self.vm.heap.class(parser)?==BLOCK_ARG;
        let center=self.field(parser,"center").truth();
        let format=if self.vm.heap.class(parser)?==FLAT_ARG{CoordinateKind::Flat(center)}else{kind(block,center)};
        let result=self.server()?.coordinates(self.command_remaining(reader)?,format,None)
            .map_err(|e|Fault::new(SYNTAX,e))?;
        let text=self.advance_command_reader(reader,result.consumed)?;
        let class=if self.field(parser,"resolver").truth(){if block{BLOCK_RESOLVER}else{FINE_RESOLVER}}else{COORDS};
        let value=self.allocate(class,Data::Text(text))?;
        self.put(value,"block",block.into())?;
        self.put(value,"center",center.into())?;
        for (name,relative)in ["isXRelative","isYRelative","isZRelative"].into_iter().zip(result.relative){
            self.put(value,name,relative.into())?;
        }
        Ok(value)
    }

    fn position_object(&mut self,position:[f64;3],class:&str)->Result<Value>{
        let value=self.new_object(class)?;
        self.set_coordinates(value,if class==BLOCK{position.map(f64::floor)}else{position})?;
        Ok(value)
    }

    pub(in crate::api) fn math_position(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let block=self.vm.heap.class(this).ok()==Some(BLOCK);
        if matches!(m.name,"block"|"fine"|"add"|"subtract"){
            let mut delta=if args.len()==1{self.coordinates(args[0])?}else{
                [arg(args,0)?.number()?,arg(args,1)?.number()?,arg(args,2)?.number()?]
            };
            let integral=m.name=="block"||block&&m.result()=="Lio/papermc/paper/math/BlockPosition;";
            if matches!(m.name,"add"|"subtract"){
                let sign=if m.name=="subtract"{-1.}else{1.};
                for (d,p) in delta.iter_mut().zip(self.coordinates(this)?){*d=p+sign**d;}
            }
            return self.position_object(delta,if integral{BLOCK}else{FINE}).map(Some);
        }
        if this==Value::Null{return Ok(None);}
        let pos=self.coordinates(this)?;
        let result=match m.name{
            "x"|"y"|"z"=>Value::Double(pos[(m.name.as_bytes()[0]-b'x') as usize]),
            "blockX"|"blockY"|"blockZ"=>Value::Int(pos[(m.name.as_bytes()[5]-b'X') as usize].floor() as i32),
            "isBlock"=>block.into(),
            "isFinite"=>pos.into_iter().all(f64::is_finite).into(),
            "toBlock"=>self.position_object(pos,BLOCK)?,
            "toCenter"=>self.position_object(pos.map(|v|v.floor()+0.5),FINE)?,
            "toVector"=>self.position_object(pos,VECTOR)?,
            "toLocation"=>{
                let world=self.level_index(arg(args,0)?)?;
                self.location_object(crate::Location{world,position:pos,rotation:[0.;2]},None)?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn coordinate_argument(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let actual=self.vm.heap.class(this).unwrap_or(m.class);
        if matches!(actual,BLOCK|FINE|POSITION) || matches!(m.class,FINE|POSITION){return self.math_position(m,this,args);}
        let value=match (actual,m.name){
            (BLOCK_ARG|FLAT_ARG|FINE_ARG|UUID_ARG,"<init>")=>{
                self.put(this,"center",args.first().is_none_or(|v|v.truth()).into())?;
                Value::Null
            }
            (BLOCK_ARG | FLAT_ARG | FINE_ARG, "getCoordinates") => self.command_argument(first()?, arg(args, 1)?)?,
            (FACTORY|UUID_ARG,"uuid")=>self.new_object(UUID_ARG)?,
            (BLOCK_ARG|FLAT_ARG|FINE_ARG|FACTORY,"blockPos"|"vec2"|"vec3"|"blockPosition"|"finePosition")=>{
                let resolver=actual==FACTORY;
                let ty=if m.name.starts_with("block"){BLOCK_ARG}else if actual==FLAT_ARG{FLAT_ARG}else{FINE_ARG};
                let parser=self.new_object(ty)?;
                self.put(parser,"center",args.first().is_none_or(|v|v.truth()).into())?;
                self.put(parser,"resolver",resolver.into())?;
                parser
            }
            (BLOCK_ARG|FLAT_ARG|FINE_ARG,"parse")=>self.parse_coordinates(this,first()?)?,
            (UUID_ARG,"parse")=>{
                let input=self.command_remaining(first()?)?;
                let len=input.bytes().take_while(|b|b.is_ascii_hexdigit()||*b==b'-').count();
                let id=calcite_java_core::uuid::parse_uuid(&input[..len]).map_err(|_|Fault::new(SYNTAX,"argument.uuid.invalid"))?;
                self.advance_command_reader(first()?,len)?;
                self.uuid(id)?
            }
            (COORDS,"isXRelative"|"isYRelative"|"isZRelative")=>self.field(this,m.name),
            (FINE_RESOLVER|BLOCK_RESOLVER,"resolve") | (COORDS,"getBlockPos") => {
                let sender=self.as_sender(self.field(first()?,"sender")).ok_or_else(Fault::null)?;
                let block=self.field(this,"block").truth();
                let format=kind(block,self.field(this,"center").truth());
                let result=self.server()?.coordinates(self.text(this)?,format,Some(sender)).map_err(|e|Fault::new(SYNTAX,e))?;
                let position = result.position.ok_or_else(Fault::null)?;
                if actual == COORDS {
                    self.native_block_pos(position.map(|v| v.floor() as i32))?
                } else {
                    self.position_object(position, if block { BLOCK } else { FINE })?
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
