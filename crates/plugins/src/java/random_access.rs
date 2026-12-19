use super::{arg, binary, io};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const FILE:&str="java/io/RandomAccessFile";
pub(super) const CHANNEL:&str="java/nio/channels/FileChannel";
pub(super) const MAP_MODE:&str="java/nio/channels/FileChannel$MapMode";
pub(super) const MAPPED:&str="java/nio/MappedByteBuffer";

impl Execution<'_>{
    pub(super) fn map_readonly(&mut self,channel:Value,start:i64,size:i64)->Result<Value>{
        if start<0||size<0||start.saturating_add(size)>io::MAX_TRANSFER as i64{
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid mapping range"));
        }
        let array=self.array("[B",&[Value::Int(size as i32)])?;
        let buffer=self.new_buffer(MAPPED,array,0,size as i32,size as i32)?;
        let read=self.virtual_call(channel,"read","(Ljava/nio/ByteBuffer;J)I",&[buffer,Value::Long(start)])?;
        if read.int()? as i64!=size{return Err(Fault::new("java/io/IOException","mapping exceeds file size"));}
        self.put(buffer,"position",Value::Int(0))?;
        self.put(buffer,"readonly",true.into())?;
        self.put(buffer,"direct",true.into())?;
        Ok(buffer)
    }

    pub(super) fn random_access(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let first=||arg(args,0);
        let channel=self.field(this,"fileChannel");
        let value=match m.name{
            "<init>"=>{
                let mode=self.text(arg(args,1)?)?.to_owned();
                if !matches!(mode.as_str(),"r"|"rw"|"rwd"|"rws"){
                    return Err(Fault::new("java/lang/IllegalArgumentException","invalid access mode"));
                }
                let path=io::checked_path(&self.vm.plugins[self.principal].data_dir,&self.file_path(first()?)?)?;
                let file=self.allocate("java/io/File",Data::Text(path.to_string_lossy().into_owned()))?;
                let mut flags=Vec::new();
                for name in if mode=="r"{&["READ"][..]}else{&["READ","WRITE","CREATE"][..]}{
                    flags.push(self.named("java/nio/file/StandardOpenOption",name)?);
                }
                let options=self.list(flags)?;
                let open=Member::new(CHANNEL,"open","(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/nio/channels/FileChannel;");
                let channel=self.io(open,Null,&[file,options]).map_err(|e|if e.class=="java/nio/file/NoSuchFileException"{
                    Fault::new("java/io/FileNotFoundException",path.to_string_lossy().into_owned())
                }else{e})?.ok_or_else(||Fault::missing(&open))?;
                self.put(this,"fileChannel",channel)?;
                self.put(this,"destination",channel)?;
                self.put(this,"sync",Int(match mode.as_str(){"rwd"=>1,"rws"=>2,_=>0}))?;
                Null
            }
            "getChannel"=>channel,
            "close"=>self.virtual_call(channel,"close","()V",&[])?,
            "getFilePointer"=>self.virtual_call(channel,"position","()J",&[])?,
            "length"=>self.virtual_call(channel,"size","()J",&[])?,
            "seek"=>{
                if first()?.long()?<0{return Err(Fault::new("java/io/IOException","negative seek offset"));}
                self.virtual_call(channel,"position","(J)Ljava/nio/channels/FileChannel;",args)?;
                Null
            }
            "setLength"=>{
                let size=first()?.long()?;
                if !(0..=io::MAX_TRANSFER as i64).contains(&size){return Err(Fault::new("java/io/IOException","invalid file size"));}
                if size>self.virtual_call(channel,"size","()J",&[])?.long()?{
                    let zero=self.array("[B",&[Int(1)])?;
                    let buffer=self.new_buffer("java/nio/ByteBuffer",zero,0,1,1)?;
                    self.virtual_call(channel,"write","(Ljava/nio/ByteBuffer;J)I",&[buffer,Long(size-1)])?;
                }else{self.virtual_call(channel,"truncate","(J)Ljava/nio/channels/FileChannel;",args)?;}
                Null
            }
            "read"=>self.read_stream(m,this,args)?,
            "readFully"=>{
                let count=args.get(2).map_or(Ok(self.bytes(first()?)?.len() as i32),|v|v.int())?;
                if self.read_stream(Member::new(FILE,"read","([BII)I"),this,args)?.int()?!=count{
                    return Err(Fault::new("java/io/EOFException","short read"));
                }
                Null
            }
            "write"=>{
                let bytes=if let Int(b)=first()?{vec![b as u8]}else{
                    let data=self.bytes(first()?)?;
                    let start=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
                    let len=args.get(2).map_or(Ok(data.len() as i32),|v|v.int())? as usize;
                    data.get(start..start.saturating_add(len)).ok_or_else(io::index_error)?.to_vec()
                };
                self.stream_write(channel,&bytes)?;
                Null
            }
            "readUTF"=>self.data_stream(m,Null,&[this])?.ok_or_else(||Fault::missing(&m))?,
            name if name.starts_with("read")=>{
                let kind=&name[4..];
                let Some(size)=binary::width(kind)else{return Ok(None)};
                let array=self.array("[B",&[Int(size as i32)])?;
                self.virtual_call(this,"readFully","([B)V",&[array])?;
                binary::decode_number(kind,self.bytes(array)?)?
            }
            name if name.starts_with("write")=>self.data_stream(m,this,args)?.ok_or_else(||Fault::missing(&m))?,
            _=>return Ok(None)
        };
        if (m.name.starts_with("write")||m.name=="setLength")&&let Int(sync @ 1..=2)=self.field(this,"sync"){
            self.virtual_call(channel,"force","(Z)V",&[(sync==2).into()])?;
        }
        Ok(Some(value))
    }
}
