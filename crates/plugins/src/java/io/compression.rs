use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use flate2::{Compression, write::{GzEncoder, ZlibEncoder}};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(crate) const GZIP:&str="java/util/zip/GZIPOutputStream";
pub(crate) const DEFLATE:&str="java/util/zip/DeflaterOutputStream";

pub(super) fn native(name:&str)->bool{matches!(name,GZIP|DEFLATE)}

#[derive(Debug)]
enum Encoder{
    Gzip(GzEncoder<Vec<u8>>),
    Zlib(ZlibEncoder<Vec<u8>>),
}

#[derive(Debug)]
pub(crate) struct Compressor(Mutex<Option<Encoder>>);

fn closed()->Fault{Fault::new("java/io/IOException","compressed stream is closed")}

impl Encoder{
    fn drain(&mut self,bytes:Option<&[u8]>)->io::Result<Vec<u8>>{
        let output=match self{
            Self::Gzip(writer)=>{
                if let Some(data)=bytes{writer.write_all(data)?;}else{writer.flush()?;}
                writer.get_mut()
            }
            Self::Zlib(writer)=>{
                if let Some(data)=bytes{writer.write_all(data)?;}else{writer.flush()?;}
                writer.get_mut()
            }
        };
        Ok(std::mem::take(output))
    }
}

impl Compressor{
    pub(super) fn write(&self,bytes:&[u8])->Result<Vec<u8>>{
        let mut guard=self.0.lock().map_err(|_|closed())?;
        Ok(guard.as_mut().ok_or_else(closed)?.drain(Some(bytes))?)
    }

    fn finish(&self,flush:bool)->Result<Vec<u8>>{
        let mut guard=self.0.lock().map_err(|_|closed())?;
        let Some(writer)=guard.as_mut()else{return Ok(Vec::new());};
        if flush{return Ok(writer.drain(None)?);}
        Ok(match guard.take().ok_or_else(closed)?{
            Encoder::Gzip(encoder)=>encoder.finish()?,
            Encoder::Zlib(encoder)=>encoder.finish()?,
        })
    }
}

impl Execution<'_>{
    pub(super) fn start_compression(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<()>{
        let target=arg(args,0)?;
        let mut stream=target;
        for _ in 0..32{
            if stream==this{return Err(closed());}
            let compressed=self.field(stream,"compressedTarget");
            let next=if compressed!=Value::Null{compressed}else{self.field(stream,"destination")};
            if next==Value::Null{stream=Value::Null;break;}
            stream=next;
        }
        if stream!=Value::Null||target==Value::Null{return Err(closed());}
        for (ty,&value) in m.arguments().zip(args).skip(1){
            match ty{
                "Z"=>self.put(this,"syncFlush",value)?,
                "I" if value.int()?<=0=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid compression buffer size")),
                "Ljava/util/zip/Deflater;"=>return Err(Fault::missing(&m)),
                _=>{}
            }
        }
        self.vm.heap.reserve(512<<10)?;
        let encoder=if m.class==GZIP{Encoder::Gzip(GzEncoder::new(Vec::new(),Compression::default()))}
            else{Encoder::Zlib(ZlibEncoder::new(Vec::new(),Compression::default()))};
        self.object_mut(this)?.data=Data::Compressor(Arc::new(Compressor(Mutex::new(Some(encoder)))));
        self.put(this,"compressedTarget",target)
    }

    pub(super) fn compressed_output(&mut self,stream:Value,data:&[u8])->Result<()>{
        if data.is_empty(){return Ok(());}
        self.stream_write(self.field(stream,"compressedTarget"),data)
    }

    pub(super) fn finish_compression(&mut self,stream:Value,operation:&str)->Result<()>{
        if self.field(stream,"closed").truth(){return Ok(());}
        let Data::Compressor(encoder)=&self.object(stream)?.data else{return Err(closed());};
        let flush=operation=="flush";
        if !flush||self.field(stream,"syncFlush").truth(){
            let output=encoder.finish(flush)?;
            self.compressed_output(stream,&output)?;
        }
        if operation=="close"{self.put(stream,"closed",true.into())?;self.object_mut(stream)?.data=Data::Empty;}
        if operation!="finish"{self.virtual_call(self.field(stream,"compressedTarget"),operation,"()V",&[])?;}
        Ok(())
    }
}
