use std::ops::Range;
use super::{Data,Execution,Fault,Result,Value};

#[derive(Clone,Debug)]
pub(crate) struct PackedArray{
    kind:u8,
    width:usize,
    bytes:Vec<u8>,
}

fn bounds()->Fault{Fault::new("java/lang/ArrayIndexOutOfBoundsException","array index out of bounds")}

impl PackedArray{
    pub(super) fn width(class:&str)->Option<usize>{
        match class{
            "[C"|"[S"=>Some(2),
            "[I"|"[F"=>Some(4),
            "[J"|"[D"=>Some(8),
            _=>None,
        }
    }

    pub(super) fn zeroed(class:&str,count:usize)->Option<Self>{
        let width=if count>=512&&(class.starts_with("[L")||class.starts_with("[[")){4}else{Self::width(class)?};
        Some(Self{kind:class.as_bytes()[1],width,bytes:vec![0;count.checked_mul(width)?]})
    }

    pub(super) fn references(&self,target:&mut Vec<Value>){
        if matches!(self.kind,b'L'|b'['){
            for word in self.bytes.chunks_exact(4){
                let id=u32::from_ne_bytes([word[0],word[1],word[2],word[3]]);
                if id!=0{target.push(Value::Ref(id as usize-1));}
            }
        }
    }

    pub(super) fn size(&self)->usize{self.bytes.capacity()}

    pub(crate) fn len(&self)->usize{self.bytes.len()/self.width}

    fn range(&self,indices:Range<usize>)->Result<Range<usize>>{
        if indices.start>indices.end||indices.end>self.len(){return Err(bounds());}
        Ok(indices.start*self.width..indices.end*self.width)
    }

    pub(crate) fn get(&self,i:usize)->Result<Value>{
        let bytes=&self.bytes[self.range(i..i.saturating_add(1))?];
        Ok(match self.kind{
            b'L'|b'['=>match u32::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?){
                0=>Value::Null,index=>Value::Ref(index as usize-1),
            },
            b'C'=>Value::Int(u16::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?).into()),
            b'S'=>Value::Int(i16::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?).into()),
            b'I'=>Value::Int(i32::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?)),
            b'F'=>Value::Float(f32::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?)),
            b'J'=>Value::Long(i64::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?)),
            b'D'=>Value::Double(f64::from_ne_bytes(bytes.try_into().map_err(|_|bounds())?)),
            _=>return Err(bounds())
        })
    }

    pub(crate) fn set(&mut self,i:usize,value:Value)->Result<()>{
        let range=self.range(i..i.saturating_add(1))?;
        let bytes=&mut self.bytes[range];
        match self.kind{
            b'L'|b'['=>{
                let id=match value{
                    Value::Null=>0,
                    Value::Ref(id)=>u32::try_from(id).ok().and_then(|i|i.checked_add(1)).ok_or_else(bounds)?,
                    _=>return Err(Fault::new("java/lang/ArrayStoreException","expected reference")),
                };
                bytes.copy_from_slice(&id.to_ne_bytes());
            }
            b'C'|b'S'=>bytes.copy_from_slice(&(value.int()? as u16).to_ne_bytes()),
            b'I'=>bytes.copy_from_slice(&value.int()?.to_ne_bytes()),
            b'F'=>bytes.copy_from_slice(&value.float()?.to_ne_bytes()),
            b'J'=>bytes.copy_from_slice(&value.long()?.to_ne_bytes()),
            b'D'=>bytes.copy_from_slice(&value.double()?.to_ne_bytes()),
            _=>return Err(bounds())
        }
        Ok(())
    }

    pub(crate) fn fill(&mut self,indices:Range<usize>,value:Value)->Result<usize>{
        self.range(indices.clone())?;
        let count=indices.len();
        for i in indices{self.set(i,value)?;}
        Ok(count)
    }

    pub(crate) fn values(&self)->Result<Vec<Value>>{
        (0..self.len()).map(|i|self.get(i)).collect()
    }
}

impl Data{
    pub(crate) fn array_len(&self)->Result<usize>{
        match self{
            Data::Bytes(data)=>Ok(data.len()),
            Data::Values(values)=>Ok(values.len()),
            Data::PackedArray(values)=>Ok(values.len()),
            _=>Err(Fault::new("java/lang/IllegalArgumentException","expected an array"))
        }
    }

    pub(crate) fn array_get(&self,index:usize)->Result<Value>{
        match self{
            Data::Bytes(bytes)=>Ok(Value::Int(*bytes.get(index).ok_or_else(bounds)? as i8 as i32)),
            Data::Values(values)=>values.get(index).copied().ok_or_else(bounds),
            Data::PackedArray(values)=>values.get(index),
            _=>Err(bounds())
        }
    }

    pub(crate) fn array_set(&mut self,index:usize,value:Value)->Result<()>{
        match self{
            Data::Bytes(bytes)=>*bytes.get_mut(index).ok_or_else(bounds)?=value.int()? as u8,
            Data::Values(values)=>*values.get_mut(index).ok_or_else(bounds)?=value,
            Data::PackedArray(values)=>values.set(index,value)?,
            _=>return Err(bounds())
        }
        Ok(())
    }
}

impl Execution<'_>{
    pub(crate) fn array_copy(&mut self,source:Value,from:usize,target:Value,to:usize,length:usize)->Result<()>{
        let input=from..from.checked_add(length).ok_or_else(bounds)?;
        let output=to..to.checked_add(length).ok_or_else(bounds)?;
        let src=self.object(source)?;
        let dst=self.object(target)?;
        if !src.class.starts_with('[')||!dst.class.starts_with('[')
            ||(src.class.len()==2||dst.class.len()==2)&&src.class!=dst.class{
            return Err(Fault::new("java/lang/ArrayStoreException","incompatible array types"));
        }
        if input.end>src.data.array_len()?||output.end>dst.data.array_len()?{return Err(bounds());}
        self.charge(length/8)?;
        if source==target{
            match &mut self.object_mut(target)?.data{
                Data::Bytes(data)=>data.copy_within(input,to),
                Data::Values(data)=>data.copy_within(input,to),
                Data::PackedArray(data)=>{
                    let range=data.range(input)?;
                    data.bytes.copy_within(range,to*data.width);
                }
                _=>return Err(bounds())
            }
            return Ok(());
        }
        match (&self.object(source)?.data,&self.object(target)?.data){
            (Data::Bytes(src),Data::Bytes(_))=>{
                let bytes=src[input].to_vec();
                let Data::Bytes(dst)=&mut self.object_mut(target)?.data else{return Err(bounds())};
                dst[output].copy_from_slice(&bytes);
            }
            (Data::PackedArray(src),Data::PackedArray(dst))=>{
                let bytes=src.bytes[src.range(input)?].to_vec();
                let dest=dst.range(output)?;
                let Data::PackedArray(dst)=&mut self.object_mut(target)?.data else{return Err(bounds())};
                dst.bytes[dest].copy_from_slice(&bytes);
            }
            _=>{
                for (i,j) in input.zip(output){
                    let value=self.object(source)?.data.array_get(i)?;
                    self.object_mut(target)?.data.array_set(j,value)?;
                }
            }
        }
        Ok(())
    }
}
