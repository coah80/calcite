use calcite_java::mth;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const MTH:&str="net/minecraft/util/Mth";
pub(super) const CONVERSIONS:&str="org/bukkit/util/NumberConversions";

fn wrap_degrees_long(angle:i64)->f32{
    let normalized=(angle%360) as f32;
    if normalized>=180.{normalized-360.}else if normalized< -180.{normalized+360.}else{normalized}
}

fn wrap_degrees_int(angle:i32)->i32{
    let normalized=angle%360;
    if normalized>=180{normalized-360}else if normalized< -180{normalized+360}else{normalized}
}

fn approach(current:f32,target:f32,increment:f32)->f32{
    let increment=increment.abs();
    if current<target{(current+increment).clamp(current,target)}else{(current-increment).clamp(target,current)}
}

fn encompassing_power_of_two(input:i32)->i32{
    let mut result=input.wrapping_sub(1);
    for shift in [1,2,4,8,16]{result|=result>>shift;}
    result.wrapping_add(1)
}

fn ceil_log2(input:i32)->i32{
    const POSITIONS:[i32;32]=[0,1,28,2,29,14,24,3,30,22,20,15,25,17,4,8,31,27,13,23,21,19,16,7,26,12,18,6,11,5,10,9];
    let input=if input!=0&&input&input.wrapping_sub(1)==0{input}else{encompassing_power_of_two(input)};
    POSITIONS[((i64::from(input)*125_613_361)>>27) as usize&31]
}

fn floor_div(a:i64,b:i64)->Result<i64>{
    if b==0{return Err(Fault::new("java/lang/ArithmeticException","/ by zero"));}
    Ok(a.div_euclid(b)-i64::from(b<0&&a.rem_euclid(b)!=0))
}

impl Execution<'_>{
    pub(super) fn mth_api(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Float,Double};
        let float=|i|arg(args,i).and_then(Value::float);
        let double=|i|arg(args,i).and_then(Value::double);
        let int=|i|arg(args,i).and_then(Value::int);
        let long=|i|arg(args,i).and_then(Value::long);
        let first=m.arguments().next().unwrap_or_default();
        let floats=first=="F";
        let doubles=first=="D";
        Ok(Some(match m.name{
            "clamp"=>crate::java::numbers::clamp(arg(args,0)?,arg(args,1)?,arg(args,2)?)?,
            "sin"=>Float(mth::sin(double(0)?)),
            "cos"=>Float(mth::cos(double(0)?)),
            "sqrt"=>Float(float(0)?.sqrt()),
            "floor" if floats=>Int(float(0)?.floor() as i32),
            "floor"=>Int(double(0)?.floor() as i32),
            "lfloor"=>Long(double(0)?.floor() as i64),
            "ceil" if floats=>Int(mth::ceil(float(0)?)),
            "ceil"=>Int(mth::ceil_double(double(0)?)),
            "ceilLong"=>Long(double(0)?.ceil() as i64),
            "abs" if floats=>Float(float(0)?.abs()),
            "abs"=>Int(int(0)?.wrapping_abs()),
            "absMax" if floats=>Float(float(0)?.abs().max(float(1)?.abs())),
            "absMax" if doubles=>Double(double(0)?.abs().max(double(1)?.abs())),
            "absMax"=>Int(int(0)?.wrapping_abs().max(int(1)?.wrapping_abs())),
            "chessboardDistance"=>Int(int(2)?.wrapping_sub(int(0)?).wrapping_abs().max(int(3)?.wrapping_sub(int(1)?).wrapping_abs())),
            "floorDiv"=>Int(floor_div(i64::from(int(0)?),i64::from(int(1)?))? as i32),
            "equal" if floats=>((float(1)?-float(0)?).abs()<1.0E-5).into(),
            "equal"=>((double(1)?-double(0)?).abs()<f64::from(1.0E-5f32)).into(),
            "positiveModulo" if floats=>{let modulo=float(1)?;Float((float(0)?%modulo+modulo)%modulo)}
            "positiveModulo" if doubles=>{let modulo=double(1)?;Double((double(0)?%modulo+modulo)%modulo)}
            "positiveModulo"=>{
                let modulo=int(1)?;
                Int((i64::from(int(0)?)-floor_div(i64::from(int(0)?),i64::from(modulo))?*i64::from(modulo)) as i32)
            }
            "isMultipleOf"=>{
                let divisor=int(1)?;
                if divisor==0{return Err(Fault::new("java/lang/ArithmeticException","/ by zero"));}
                (int(0)?.wrapping_rem(divisor)==0).into()
            }
            "packDegrees"=>Int(i32::from(mth::pack_degrees(float(0)?))),
            "unpackDegrees"=>Float((int(0)? as i8 as i32*360) as f32/256.),
            "wrapDegrees" if floats=>Float(mth::wrap_degrees(float(0)?)),
            "wrapDegrees" if doubles=>Double(mth::wrap_degrees_double(double(0)?)),
            "wrapDegrees" if first=="J"=>Float(wrap_degrees_long(long(0)?)),
            "wrapDegrees"=>Int(wrap_degrees_int(int(0)?)),
            "wrapDegrees90"=>Float(mth::wrap_degrees_90(float(0)?)),
            "degreesDifference"=>Float(mth::wrap_degrees(float(1)?-float(0)?)),
            "degreesDifferenceAbs"=>Float(mth::wrap_degrees(float(1)?-float(0)?).abs()),
            "rotateIfNecessary"=>{
                let (target,limit)=(float(1)?,float(2)?);
                Float(target-mth::wrap_degrees(target-float(0)?).clamp(-limit,limit))
            }
            "approach"=>Float(approach(float(0)?,float(1)?,float(2)?)),
            "approachDegrees"=>{
                let current=float(0)?;
                Float(approach(current,current+mth::wrap_degrees(float(1)?-current),float(2)?))
            }
            "frac" if floats=>{let n=float(0)?;Float(n-n.floor() as i32 as f32)}
            "frac"=>{let n=double(0)?;Double(n-n.floor() as i64 as f64)}
            "lerp" if floats=>{let (a,p0,p1)=(float(0)?,float(1)?,float(2)?);Float(p0+a*(p1-p0))}
            "lerp" if m.descriptor.ends_with("Vec3;")=>{
                let alpha=double(0)?;
                let (from,to)=(self.coordinates(arg(args,1)?)?,self.coordinates(arg(args,2)?)?);
                let vector=self.new_object(super::packets::VEC)?;
                self.set_coordinates(vector,[0,1,2].map(|i|from[i]+alpha*(to[i]-from[i])))?;
                vector
            }
            "lerp"=>{let (a,p0,p1)=(double(0)?,double(1)?,double(2)?);Double(p0+a*(p1-p0))}
            "clampedLerp" if floats=>{
                let (factor,min,max)=(float(0)?,float(1)?,float(2)?);
                Float(if factor<0.{min}else if factor>1.{max}else{min+factor*(max-min)})
            }
            "clampedLerp"=>{
                let (factor,min,max)=(double(0)?,double(1)?,double(2)?);
                Double(if factor<0.{min}else if factor>1.{max}else{min+factor*(max-min)})
            }
            "inverseLerp" if floats=>{let (v,min,max)=(float(0)?,float(1)?,float(2)?);Float((v-min)/(max-min))}
            "inverseLerp"=>{let (v,min,max)=(double(0)?,double(1)?,double(2)?);Double((v-min)/(max-min))}
            "map"|"clampedMap" if floats=>{
                let (v,from_min,from_max,to_min,to_max)=(float(0)?,float(1)?,float(2)?,float(3)?,float(4)?);
                let factor=(v-from_min)/(from_max-from_min);
                Float(if m.name=="clampedMap"&&factor<0.{to_min}else if m.name=="clampedMap"&&factor>1.{to_max}else{to_min+factor*(to_max-to_min)})
            }
            "map"|"clampedMap"=>{
                let (v,from_min,from_max,to_min,to_max)=(double(0)?,double(1)?,double(2)?,double(3)?,double(4)?);
                let factor=(v-from_min)/(from_max-from_min);
                Double(if m.name=="clampedMap"&&factor<0.{to_min}else if m.name=="clampedMap"&&factor>1.{to_max}else{to_min+factor*(to_max-to_min)})
            }
            "lerpInt"=>{let (a,p0,p1)=(float(0)?,int(1)?,int(2)?);Int(p0.wrapping_add((a*p1.wrapping_sub(p0) as f32).floor() as i32))}
            "lerpDiscrete"=>{
                let (a,p0,p1)=(float(0)?,int(1)?,int(2)?);
                let delta=p1.wrapping_sub(p0);
                Int(p0.wrapping_add((a*delta.wrapping_sub(1) as f32).floor() as i32).wrapping_add(i32::from(a>0.)))
            }
            "rotLerp" if floats=>{let (a,from,to)=(float(0)?,float(1)?,float(2)?);Float(from+a*mth::wrap_degrees(to-from))}
            "rotLerp"=>{let (a,from,to)=(double(0)?,double(1)?,double(2)?);Double(from+a*mth::wrap_degrees_double(to-from))}
            "atan2"=>Double(mth::atan2(double(0)?,double(1)?)),
            "invSqrt" if floats=>Float(1./float(0)?.sqrt()),
            "invSqrt"=>Double(1./double(0)?.sqrt()),
            "sign"=>{let n=double(0)?;Int(if n==0.{0}else if n>0.{1}else{-1})}
            "square" if floats=>{let n=float(0)?;Float(n*n)}
            "square" if doubles=>{let n=double(0)?;Double(n*n)}
            "square" if first=="J"=>{let n=long(0)?;Long(n.wrapping_mul(n))}
            "square"=>{let n=int(0)?;Int(n.wrapping_mul(n))}
            "cube"=>{let n=float(0)?;Float(n*n*n)}
            "smoothstep"=>{let x=float(0)?;Float(x*x*x*(x*(x*6.-15.)+10.))}
            "smoothstepDerivative"=>{let x=float(0)?;Float(30.*x*x*(x-1.)*(x-1.))}
            "lengthSquared"|"length" if floats=>{
                let squared=(0..args.len()).map(|i|float(i).map(|n|n*n)).sum::<Result<f32>>()?;
                Float(if m.name=="length"{squared.sqrt()}else{squared})
            }
            "lengthSquared"|"length"=>{
                let squared=(0..args.len()).map(|i|double(i).map(|n|n*n)).sum::<Result<f64>>()?;
                Double(if m.name=="length"{squared.sqrt()}else{squared})
            }
            "isPowerOfTwo" if first=="J"=>{let n=long(0)?;(n!=0&&n&n.wrapping_sub(1)==0).into()}
            "isPowerOfTwo"=>{let n=int(0)?;(n!=0&&n&n.wrapping_sub(1)==0).into()}
            "smallestEncompassingPowerOfTwo"=>Int(encompassing_power_of_two(int(0)?)),
            "ceillog2"=>Int(ceil_log2(int(0)?)),
            "log2"=>{let n=int(0)?;Int(ceil_log2(n)-i32::from(!(n!=0&&n&n.wrapping_sub(1)==0)))}
            "murmurHash3Mixer"=>{
                let mut hash=int(0)?;
                hash^=((hash as u32)>>16) as i32;
                hash=hash.wrapping_mul(-2_048_144_789);
                hash^=((hash as u32)>>13) as i32;
                hash=hash.wrapping_mul(-1_028_477_387);
                Int(hash^((hash as u32)>>16) as i32)
            }
            "positiveCeilDiv" if first=="J"=>Long(floor_div(long(0)?.wrapping_neg(),long(1)?)?.wrapping_neg()),
            "positiveCeilDiv"=>Int(floor_div(-i64::from(int(0)?),i64::from(int(1)?))?.wrapping_neg() as i32),
            "roundToward" if first=="J"=>{let multiple=long(1)?;Long(floor_div(long(0)?.wrapping_neg(),multiple)?.wrapping_neg().wrapping_mul(multiple))}
            "roundToward"=>{let multiple=int(1)?;Int((floor_div(-i64::from(int(0)?),i64::from(multiple))?.wrapping_neg() as i32).wrapping_mul(multiple))}
            "quantize"=>{let resolution=int(1)?;Int(((double(0)?/f64::from(resolution)).floor() as i32).wrapping_mul(resolution))}
            "getSeed" if args.len()==3=>{
                let (x,y,z)=(int(0)?,int(1)?,int(2)?);
                let mut seed=i64::from(x.wrapping_mul(3_129_871))^i64::from(z).wrapping_mul(116_129_781)^i64::from(y);
                seed=seed.wrapping_mul(seed).wrapping_mul(42_317_861).wrapping_add(seed.wrapping_mul(11));
                Long(seed>>16)
            }
            "getInt"=>{
                let input=arg(args,0)?;
                let parsed=if input==Value::Null{None}else{self.text(input)?.parse::<i32>().ok()};
                Int(parsed.unwrap_or(int(1)?))
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn number_conversions(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Float,Double};
        let floats=m.arguments().next()==Some("F");
        let double=|i|arg(args,i).and_then(Value::double);
        Ok(Some(match m.name{
            "floor"=>Int(double(0)?.floor() as i32),
            "ceil"=>Int(double(0)?.ceil() as i32),
            "round"=>Int((double(0)?+0.5).floor() as i32),
            "square"=>{let n=double(0)?;Double(n*n)}
            "isFinite" if floats=>arg(args,0)?.float()?.is_finite().into(),
            "isFinite"=>double(0)?.is_finite().into(),
            "checkFinite"=>{
                let finite=if floats{arg(args,0)?.float()?.is_finite()}else{double(0)?.is_finite()};
                if !finite{
                    let message=self.describe(arg(args,1)?,"null")?;
                    return Err(Fault::new("java/lang/IllegalArgumentException",&message));
                }
                Value::Null
            }
            "toInt"|"toFloat"|"toDouble"|"toLong"|"toShort"|"toByte"=>{
                let input=arg(args,0)?;
                let class=self.vm.heap.class(input).unwrap_or_default();
                let number=match self.field(input,"value"){
                    value@(Int(_)|Long(_)|Float(_)|Double(_)) if !matches!(class,"java/lang/Boolean"|"java/lang/Character")=>Some(value),
                    _=>None,
                };
                let text=if number.is_none()&&input!=Value::Null{self.describe(input,"")?}else{String::new()};
                let whole=|value:Value|match value{Int(n)=>i64::from(n),Long(n)=>n,Float(n)=>n as i64,Double(n)=>n as i64,_=>0};
                let real=|value:Value|match value{Int(n)=>f64::from(n),Long(n)=>n as f64,Float(n)=>f64::from(n),Double(n)=>n,_=>0.};
                match m.name{
                    "toFloat"=>Float(number.map_or_else(||text.trim().parse().unwrap_or_default(),|v|real(v) as f32)),
                    "toDouble"=>Double(number.map_or_else(||text.trim().parse().unwrap_or_default(),real)),
                    "toLong"=>Long(number.map_or_else(||text.parse().unwrap_or_default(),whole)),
                    "toShort"=>Int(number.map_or_else(||text.parse::<i16>().unwrap_or_default(),|v|whole(v) as i16).into()),
                    "toByte"=>Int(number.map_or_else(||text.parse::<i8>().unwrap_or_default(),|v|whole(v) as i8).into()),
                    _=>Int(number.map_or_else(||text.parse().unwrap_or_default(),|v|whole(v) as i32)),
                }
            }
            _=>return Ok(None),
        }))
    }
}
