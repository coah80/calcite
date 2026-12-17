use std::sync::{Arc,Mutex};

use flate2::{Compress,Compression,Decompress,FlushCompress,FlushDecompress,Status};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::java) const DEFLATER:&str="java/util/zip/Deflater";
pub(in crate::java) const INFLATER:&str="java/util/zip/Inflater";

#[derive(Debug)]
pub(crate) enum Codec{
    Deflate(Compress),
    Inflate(Decompress),
}

fn compression(level:i32)->Result<Compression>{
    match level{
        -1=>Ok(Compression::default()),
        n @ 0..=9=>Ok(Compression::new(n as u32)),
        _=>Err(Fault::new("java/lang/IllegalArgumentException","invalid compression level"))
    }
}

fn closed()->Fault{Fault::new("java/lang/NullPointerException","compression stream closed")}

impl Codec{
    fn process(&mut self,input:&[u8],output:&mut [u8],finish:bool,flush:i32)->Result<(usize,usize,bool)>{
        let (read,written,status)=match self{
            Self::Deflate(codec)=>{
                let mode=if finish{FlushCompress::Finish}else{match flush{
                    0=>FlushCompress::None,
                    2=>FlushCompress::Sync,
                    3=>FlushCompress::Full,
                    _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid flush mode"))
                }};
                let (read,written)=(codec.total_in(),codec.total_out());
                let status=codec.compress(input,output,mode)
                    .map_err(|e|Fault::new("java/lang/InternalError",e.to_string()))?;
                (codec.total_in()-read,codec.total_out()-written,status)
            }
            Self::Inflate(codec)=>{
                let (read,written)=(codec.total_in(),codec.total_out());
                let status=codec.decompress(input,output,FlushDecompress::None)
                    .map_err(|e|Fault::new("java/util/zip/DataFormatException",e.to_string()))?;
                (codec.total_in()-read,codec.total_out()-written,status)
            }
        };
        Ok((read as usize,written as usize,status==Status::StreamEnd))
    }
}

impl Execution<'_>{
    fn zip_buffer(&mut self,args:&[Value])->Result<(Value,i32)>{
        let input=arg(args,0)?;
        if self.vm.heap.class(input)?!="[B"{
            return Ok((input,args.get(1).map_or(Ok(0),|v|v.int())?));
        }
        let size=self.bytes(input)?.len() as i32;
        let (start,end)=if args.len()>=3{
            let start=args[1].int()?;
            let end=start.checked_add(args[2].int()?).ok_or_else(super::index_error)?;
            if start<0||end<start||end>size{return Err(super::index_error());}
            (start,end)
        }else{(0,size)};
        let buffer=self.new_buffer("java/nio/ByteBuffer",input,start,end,size)?;
        Ok((buffer,args.get(if args.len()>=3{3}else{1}).map_or(Ok(0),|v|v.int())?))
    }

    fn zip_reset(&mut self,this:Value)->Result<()>{
        self.put(this,"input",Value::Null)?;
        for key in ["finish","finished"]{self.put(this,key,false.into())?;}
        for key in ["getBytesRead","getBytesWritten"]{self.put(this,key,Value::Long(0))?;}
        Ok(())
    }

    pub(super) fn zip_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let input=self.field(this,"input");
        let value=match m.name{
            "<init>"=>{
                let deflate=m.class==DEFLATER;
                let raw=args.get(usize::from(deflate)).is_some_and(|v|v.truth());
                self.vm.heap.reserve(512<<10)?;
                let codec=if deflate{
                    let level=compression(args.first().map_or(Ok(-1),|v|v.int())?)?;
                    Codec::Deflate(Compress::new(level,!raw))
                }else{Codec::Inflate(Decompress::new(!raw))};
                self.object_mut(this)?.data=Data::Zlib(Arc::new(Mutex::new(codec)));
                self.put(this,"raw",raw.into())?;
                self.zip_reset(this)?;
                Null
            }
            "end"|"close"=>{
                self.object_mut(this)?.data=Data::Empty;
                self.put(this,"input",Null)?;
                Null
            }
            "finished"=>self.field(this,"finished"),
            "finish"=>{self.put(this,"finish",true.into())?;Null}
            "setInput"=>{
                let (buffer,_)=self.zip_buffer(args)?;
                self.put(this,"input",buffer)?;
                Null
            }
            "getRemaining"|"needsInput"=>{
                let count=if input==Null{0}else{self.buffer_segment(input)?.len()};
                if m.name=="needsInput"{(count==0).into()}else{Int(count as i32)}
            }
            _ if !matches!(self.object(this)?.data,Data::Zlib(_))=>return Err(closed()),
            "setLevel" if m.class==DEFLATER=>{
                let level=compression(arg(args,0)?.int()?)?;
                let Data::Zlib(codec)=&self.object(this)?.data else{return Err(closed())};
                let mut state=codec.lock().map_err(|_|closed())?;
                let Codec::Deflate(stream)=&mut *state else{return Err(closed())};
                stream.set_level(level).map_err(|e|Fault::new("java/lang/InternalError",e.to_string()))?;
                Null
            }
            "getBytesRead"|"getBytesWritten"=>self.field(this,m.name),
            "getTotalIn"|"getTotalOut"=>Int(self.field(this,if m.name=="getTotalIn"{"getBytesRead"}else{"getBytesWritten"}).long()? as i32),
            "reset"=>{
                let Data::Zlib(codec)=&self.object(this)?.data else{return Err(closed())};
                match &mut *codec.lock().map_err(|_|closed())?{
                    Codec::Deflate(stream)=>stream.reset(),
                    Codec::Inflate(stream)=>stream.reset(!self.field(this,"raw").truth())
                }
                self.zip_reset(this)?;
                Null
            }
            "deflate"|"inflate"=>{
                let (target,flush)=self.zip_buffer(args)?;
                if self.field(target,"readonly").truth(){return Err(Fault::new("java/nio/ReadOnlyBufferException","read-only buffer"));}
                let size=self.buffer_segment(target)?.len().min(super::MAX_FILE);
                let mut output=vec![0;size];
                let bytes=if input==Null{&[][..]}else{self.buffer_segment(input)?};
                let Data::Zlib(codec)=&self.object(this)?.data else{return Err(closed())};
                let (read,written,finished)=codec.lock().map_err(|_|closed())?
                    .process(bytes,&mut output,self.field(this,"finish").truth(),flush)?;
                self.charge(1+(read+written)/8)?;
                let offset=self.field(target,"offset").int().unwrap_or_default()+self.field(target,"position").int()?;
                self.write_slice(self.field(target,"array"),offset as usize,&output[..written])?;
                for (buffer,key,count) in [(input,"getBytesRead",read),(target,"getBytesWritten",written)]{
                    if count!=0{
                        self.put(buffer,"position",Int(self.field(buffer,"position").int()?+count as i32))?;
                        self.put(this,key,Long(self.field(this,key).long()?+count as i64))?;
                    }
                }
                if finished{self.put(this,"finished",true.into())?;}
                Int(written as i32)
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    fn drain(stream:&mut Codec,input:&[u8])->(usize,Vec<u8>){
        let mut read=0;
        let mut bytes=Vec::new();
        loop{
            let mut chunk=[0;13];
            let (consumed,written,finished)=stream.process(&input[read..],&mut chunk,true,0).unwrap();
            read+=consumed;
            bytes.extend_from_slice(&chunk[..written]);
            if finished{return (read,bytes);}
            assert!(consumed+written>0);
        }
    }

    #[test]
    fn streaming_compression_preserves_unconsumed_input(){
        let input=(0..=255).cycle().take(16384).collect::<Vec<u8>>();
        for header in [false,true]{
            let mut encoder=Codec::Deflate(Compress::new(Compression::fast(),header));
            let mut decoder=Codec::Inflate(Decompress::new(header));
            for data in [&input[..],&input[..357]]{
                let (read,mut zipped)=drain(&mut encoder,data);
                assert_eq!(read,data.len());
                let length=zipped.len();
                zipped.extend_from_slice(b"trailing input");
                let (read,plain)=drain(&mut decoder,&zipped);
                assert_eq!(read,length);
                assert_eq!(plain,data);
                if let Codec::Deflate(stream)=&mut encoder{stream.reset();}
                if let Codec::Inflate(stream)=&mut decoder{stream.reset(header);}
            }
        }
    }
}
