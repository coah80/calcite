use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

pub(super) const ANGLE:&str="org/bukkit/util/EulerAngle";
const AXES:[&str;3]=["x","y","z"];

impl Execution<'_>{
    fn angles(&self,angle:Value)->Result<[f64;3]>{
        let [x,y,z]=AXES.map(|axis|self.field(angle,axis).double());
        Ok([x?,y?,z?])
    }

    pub(super) fn euler_angle(&mut self,angles:[f64;3])->Result<Value>{
        let angle=self.new_object(ANGLE)?;
        for (axis,value) in AXES.into_iter().zip(angles){self.put(angle,axis,Value::Double(value))?;}
        Ok(angle)
    }

    pub(super) fn euler_angle_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let numbers=||->Result<[f64;3]>{Ok([arg(args,0)?.double()?,arg(args,1)?.double()?,arg(args,2)?.double()?])};
        Ok(Some(match m.name{
            "<init>"=>{
                for (axis,value) in AXES.into_iter().zip(numbers()?){self.put(this,axis,Value::Double(value))?;}
                Value::Null
            }
            "getX"|"getY"|"getZ"=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            "setX"|"setY"|"setZ"=>{
                let mut angles=self.angles(this)?;
                angles[usize::from(m.name.as_bytes()[3]-b'X')]=arg(args,0)?.double()?;
                self.euler_angle(angles)?
            }
            "add"|"subtract"=>{
                let sign=if m.name=="add"{1.}else{-1.};
                let (base,delta)=(self.angles(this)?,numbers()?);
                self.euler_angle([0,1,2].map(|i|base[i]+sign*delta[i]))?
            }
            "equals"=>{
                let other=arg(args,0)?;
                (self.vm.heap.class(other).ok()==Some(ANGLE)&&self.angles(this)?.map(f64::to_bits)==self.angles(other)?.map(f64::to_bits)).into()
            }
            "hashCode"=>{
                let hash=self.angles(this)?.into_iter().fold(7i32,|hash,value|{
                    let bits=value.to_bits();
                    hash.wrapping_mul(53).wrapping_add((bits^(bits>>32)) as i32)
                });
                Value::Int(hash)
            }
            "toString"=>{
                let [x,y,z]=self.angles(this)?;
                self.string(format!("EulerAngle{{x={x}, y={y}, z={z}}}"))?
            }
            _=>return Ok(None),
        }))
    }
}
