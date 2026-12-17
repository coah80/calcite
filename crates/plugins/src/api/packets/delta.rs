use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

const CODEC:&str="net/minecraft/network/protocol/game/VecDeltaCodec";
const LINEAR:&str="net/minecraft/network/protocol/game/VecDelta$Linear";
const STEPS:f64=4096.0;
const AXES:[&str;3]=["xa","ya","za"];
pub(in crate::api) const VEC_STREAM:&str="VEC3";
pub(in crate::api) const LP_STREAM:&str="LP_VEC3";

pub(super) fn native(class:&str)->bool{matches!(class,CODEC|LINEAR)}
pub(super) fn assignable(name:&str,target:&str)->bool{name==LINEAR&&target==super::DELTA}

fn encode(value:f64)->i64{(value*STEPS).round() as i64}
fn decode(value:i64)->f64{value as f64/STEPS}
fn too_big(delta:[i64;3])->bool{delta.iter().any(|d|!(-32768..=32767).contains(d))}

impl Execution<'_>{
    fn codec_base(&self,codec:Value)->Result<[f64;3]>{
        let base=self.field(codec,"base");
        if base==Value::Null{Ok([0.;3])}else{self.coordinates(base)}
    }

    fn native_vec(&mut self,xyz:[f64;3])->Result<Value>{
        let object=self.new_object(super::VEC)?;
        self.set_coordinates(object,xyz)?;
        Ok(object)
    }

    fn encode_delta(&self,codec:Value,pos:Value)->Result<[i64;3]>{
        let base=self.codec_base(codec)?;
        let pos=self.coordinates(pos)?;
        Ok([0,1,2].map(|i|encode(pos[i])-encode(base[i])))
    }

    pub(in crate::api) fn vec_stream(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let low=match self.text(this)?{VEC_STREAM=>false,LP_STREAM=>true,_=>return Ok(None)};
        let buffer=arg(args,0)?;
        if m.name=="decode"{
            let xyz=self.read_packet(buffer,|reader|{
                let read=|reader:&mut calcite_protocol::Reader<'_>|if low{calcite_protocol::play::read_lp_vec3(reader)}else{
                    Ok([reader.f64()?,reader.f64()?,reader.f64()?])
                };
                read(reader).map_err(|_|crate::vm::Fault::new("io/netty/handler/codec/DecoderException","invalid vector"))
            })?;
            return self.native_vec(xyz).map(Some);
        }
        let xyz=self.coordinates(arg(args,1)?)?;
        let mut packet=calcite_protocol::PacketWriter::new(0);
        if low{calcite_protocol::play::write_lp_vec3(&mut packet,xyz);}else{for value in xyz{packet.f64(value);}}
        self.write_packet_bytes(buffer,&packet.finish()[1..])?;
        Ok(Some(Value::Null))
    }

    pub(super) fn linear_delta(&self,delta:Value)->Result<Option<[i16;3]>>{
        if self.vm.heap.class(delta)?!=LINEAR{return Ok(None);}
        let mut steps=[0;3];
        for (step,axis) in steps.iter_mut().zip(AXES){*step=self.field(delta,axis).int()? as i16;}
        Ok(Some(steps))
    }

    fn new_linear(&mut self,delta:[i64;3])->Result<Value>{
        let object=self.new_object(LINEAR)?;
        for (step,axis) in delta.into_iter().zip(AXES){self.put(object,axis,Value::Int(i32::from(step as i16)))?;}
        Ok(object)
    }

    pub(super) fn native_delta_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Long,Double,Null};
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (LINEAR,"<init>")=>{
                for (i,axis) in AXES.into_iter().enumerate(){self.put(this,axis,arg(args,i)?)?;}
                Null
            }
            (LINEAR,"xa"|"ya"|"za")=>self.field(this,m.name),
            (CODEC,"<init>")=>Null,
            (CODEC,"encode")=>Long(encode(first()?.double()?)),
            (CODEC,"decode") if args.len()==1=>Double(decode(first()?.long()?)),
            (CODEC,"encodingPrecisionLoss")=>{
                let value=first()?.double()?;
                Double(decode(encode(value))-value)
            }
            (CODEC,"isDeltaTooBig")=>too_big([first()?.long()?,arg(args,1)?.long()?,arg(args,2)?.long()?]).into(),
            (CODEC,"setBase")=>{self.put(this,"base",first()?)?;Null}
            (CODEC,"getBase")=>{
                let base=self.codec_base(this)?;
                self.native_vec(base)?
            }
            (CODEC,"encodeX"|"encodeY"|"encodeZ")=>{
                let axis=usize::from(m.name.as_bytes()[6]-b'X');
                Long(self.encode_delta(this,first()?)?[axis])
            }
            (CODEC,"decode")=>{
                let base=self.codec_base(this)?;
                let delta=[first()?.long()?,arg(args,1)?.long()?,arg(args,2)?.long()?];
                let xyz=[0,1,2].map(|i|if delta[i]==0{base[i]}else{decode(encode(base[i])+delta[i])});
                self.native_vec(xyz)?
            }
            (CODEC,"delta")=>{
                let base=self.codec_base(this)?;
                let pos=self.coordinates(first()?)?;
                self.native_vec([0,1,2].map(|i|pos[i]-base[i]))?
            }
            (CODEC,"tryEncode") if m.descriptor.starts_with("(Lnet/minecraft/world/phys/Vec3;")=>{
                let delta=self.encode_delta(this,first()?)?;
                if too_big(delta){Null}else{self.new_linear(delta)?}
            }
            _=>return Ok(None),
        }))
    }
}
