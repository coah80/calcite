use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use calcite_data::{Direction, pack_block_position, unpack_block_position};

pub(in crate::api) const BLOCK:&str="net/minecraft/core/BlockPos";
const MUTABLE:&str="net/minecraft/core/BlockPos$MutableBlockPos";
const VECTOR:&str="net/minecraft/core/Vec3i";
const DIRECTION:&str="net/minecraft/core/Direction";

pub(super) fn native(class:&str)->bool{matches!(class,BLOCK|MUTABLE|VECTOR|DIRECTION)}
pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(BLOCK|MUTABLE,VECTOR)|(MUTABLE,BLOCK))
}

impl Execution<'_>{
    pub(in crate::api) fn native_block_pos(&mut self,pos:[i32;3])->Result<Value>{
        let object=self.new_object(BLOCK)?;
        self.set_coordinates(object,pos.map(f64::from))?;
        Ok(object)
    }

    fn direction(&self,value:Value)->Result<Direction>{
        Ok(Direction::ALL[self.field(value,"ordinal").int()?.rem_euclid(6) as usize])
    }

    fn block_position_args(&self,args:&[Value])->Result<[i32;3]>{
        match args{
            []=>Ok([0;3]),
            [Value::Long(value)]=>Ok(unpack_block_position(*value)),
            [Value::Double(x),Value::Double(y),Value::Double(z)]=>Ok([*x,*y,*z].map(|c|c.floor() as i32)),
            _=>self.position_from(args),
        }
    }

    pub(super) fn native_position_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        if m.class==DIRECTION{
            return Ok(Some(match m.name{
                "getStepX"|"getStepY"|"getStepZ"=>Int(self.direction(this)?.offset()[axis(m.name)]),
                "get3DDataValue"=>self.field(this,"ordinal"),
                "getOpposite"=>self.enum_at(DIRECTION,self.direction(this)?.opposite() as i32)?,
                "getName"|"getSerializedName"=>self.string(self.text(this)?.to_ascii_lowercase())?,
                "from3DDataValue"=>self.enum_at(DIRECTION,(first()?.int()?%6).abs())?,
                _=>return Ok(None),
            }));
        }
        let result=match m.name{
            "<init>"|"set"=>{
                let pos=self.block_position_args(args)?;
                self.set_coordinates(this,pos.map(f64::from))?;
                if m.name=="set"{this}else{Null}
            }
            "of"|"containing"=>self.native_block_pos(self.block_position_args(args)?)?,
            "asLong"=>{
                let [x,y,z]=if args.is_empty(){self.position_from(&[this])?}else{self.position_from(args)?};
                Value::Long(pack_block_position(x,y,z))
            }
            "getX"|"getY"|"getZ"=>{
                let pos=if args.is_empty(){self.position_from(&[this])?}else{unpack_block_position(first()?.long()?)};
                Int(pos[axis(m.name)])
            }
            "immutable" if self.vm.heap.class(this)?==MUTABLE=>self.native_block_pos(self.position_from(&[this])?)?,
            "immutable"=>this,
            "mutable"=>{
                let pos=self.position_from(&[this])?;
                let mut_pos=self.new_object(MUTABLE)?;
                self.set_coordinates(mut_pos,pos.map(f64::from))?;
                mut_pos
            }
            "setY" if self.vm.heap.class(this)?==MUTABLE=>{
                let mut pos=self.position_from(&[this])?;
                pos[1]=first()?.int()?;
                self.set_coordinates(this,pos.map(f64::from))?;
                this
            }
            "offset"|"subtract"|"relative"|"above"|"below"|"north"|"south"|"east"|"west"|"move"=>{
                let mut pos=self.position_from(&[this])?;
                let (delta,count)=if matches!(m.name,"offset"|"subtract")||args.len()==3 {
                    (self.position_from(args)?,if m.name=="subtract"{-1}else{1})
                }else{
                    let (direction,count)=match m.name{
                        "above"=>(Direction::Up,args.first()),
                        "below"=>(Direction::Down,args.first()),
                        "north"=>(Direction::North,args.first()),
                        "south"=>(Direction::South,args.first()),
                        "west"=>(Direction::West,args.first()),
                        "east"=>(Direction::East,args.first()),
                        _=>(self.direction(first()?)?,args.get(1)),
                    };
                    (direction.offset(),count.copied().map(Value::int).transpose()?.unwrap_or(1))
                };
                for (c,step) in pos.iter_mut().zip(delta){*c=c.wrapping_add(step.wrapping_mul(count));}
                if m.name=="move"{
                    self.set_coordinates(this,pos.map(f64::from))?;
                    this
                }else{self.native_block_pos(pos)?}
            }
            "equals"=> (self.is_instance(first()?,VECTOR)?&&self.coordinates(this)?==self.coordinates(first()?)?).into(),
            "hashCode"=>{
                let [x,y,z]=self.position_from(&[this])?;
                Int(y.wrapping_add(z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(x))
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

fn axis(method:&str)->usize{
    if method.ends_with('X'){0}else if method.ends_with('Y'){1}else{2}
}
