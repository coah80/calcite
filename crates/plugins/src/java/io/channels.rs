use std::fs::{self,OpenOptions,TryLockError};
use std::io::{Read,Write,Seek,SeekFrom};
use std::sync::Arc;

use super::{arg, path_string, Data, Execution, Fault, Member, Result, Value, FILES, MAX_TRANSFER};

pub(super) const FILE_LOCK:&str="java/nio/channels/FileLock";
pub(super) const FILE_CHANNEL: &str = "java/nio/channels/FileChannel";
const ASYNC: &str = "java/nio/channels/AsynchronousFileChannel";
const CHANNELS: &str = "java/nio/channels/Channels";
const READABLE: &str = "java/nio/channels/ReadableByteChannel";
const WRITABLE: &str = "java/nio/channels/WritableByteChannel";

fn invalid_position() -> Fault {
    Fault::new("java/lang/IllegalArgumentException","channel position outside supported range")
}

fn position(value: Value) -> Result<usize> {
    usize::try_from(value.long()?).ok().filter(|n| *n <= MAX_TRANSFER).ok_or_else(invalid_position)
}

impl Execution<'_> {
    pub(super) fn output_channel(&mut self,stream:Value,file:Value,options:Option<Value>,append:bool)->Result<()>{
        let mut flags=if let Some(options)=options{self.vm.heap.values(options)?.into_owned()}else{Vec::new()};
        if flags.is_empty(){
            for name in ["CREATE",if append{"APPEND"}else{"TRUNCATE_EXISTING"}]{
                flags.push(self.named("java/nio/file/StandardOpenOption",name)?);
            }
        }else if flags.iter().any(|&v|self.text(v).ok()==Some("READ")){
            return Err(Fault::new("java/lang/IllegalArgumentException","READ not allowed for output streams"));
        }
        flags.push(self.named("java/nio/file/StandardOpenOption","WRITE")?);
        let options=self.list(flags)?;
        let channel=self.open_file_channel(file,options,FILE_CHANNEL)?;
        self.put(stream,"file",file)?;
        self.put(stream,"fileChannel",channel)?;
        self.put(stream,"destination",channel)
    }

    fn open_file_channel(&mut self, file:Value, options:Value, class:&str) -> Result<Value> {
        let flags = self.vm.heap.values(options)?;
        let has = |name| flags.iter().any(|&v| self.text(v).ok()==Some(name));
        let append = has("APPEND");
        let write = append || has("WRITE");
        let read = !write || has("READ");
        let truncate = write && has("TRUNCATE_EXISTING");
        let delete = has("DELETE_ON_CLOSE");
        if append && (read || truncate) {
            return Err(Fault::new("java/lang/IllegalArgumentException","APPEND conflicts with READ or TRUNCATE_EXISTING"));
        }
        let (data,pos)=if self.field(file,super::archive::PROVIDER)!=Value::Null{
            if write||delete{return Err(Fault::new("java/nio/file/ReadOnlyFileSystemException","archive channel is read-only"));}
            (Data::Bytes(self.read_path(file)?),0)
        }else{
            let path=if write||delete{self.file_path(file)?}else{self.input_path(file)?.0};
        let exists = path.try_exists()?;
        if exists && write && has("CREATE_NEW") {
            return Err(Fault::new("java/nio/file/FileAlreadyExistsException",path_string(&path)));
        }
        if !exists && !(write && (has("CREATE") || has("CREATE_NEW"))) {
            return Err(Fault::new("java/nio/file/NoSuchFileException",path_string(&path)));
        }
        let create=write&&has("CREATE");
        let exclusive=write&&has("CREATE_NEW");
        self.vm.open_files.retain(|file|file.strong_count()!=0);
        if self.vm.open_files.len()>=128{return Err(Fault::new("java/io/IOException","too many open plugin channels"));}
        if write{
            self.charge_write(0)?;
            if let Some(parent)=path.parent(){super::create_directory(parent,true)?;}
            #[cfg(unix)]
            if exists&&std::os::unix::fs::MetadataExt::nlink(&fs::metadata(&path)?)>1{return Err(super::denied());}
        }
        let mut opts=OpenOptions::new();
        opts.read(read).write(write).truncate(truncate).create(create).create_new(exclusive);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts,0o600);
        let handle=Arc::new(opts.open(path)?);
        let len=handle.metadata()?.len();
        if len>MAX_TRANSFER as u64{return Err(invalid_position());}
        let pos=if append{len}else{0};
        self.vm.open_files.push(Arc::downgrade(&handle));
            (Data::File(handle),pos)
        };
        let channel=self.allocate(class,data)?;
        self.put(channel,"file",file)?;
        self.put(channel,"cursor",Value::Int(pos as i32))?;
        self.put(channel,"append",append.into())?;
        self.put(channel,"readable",read.into())?;
        self.put(channel,"writable",write.into())?;
        self.put(channel,"deleteOnClose",delete.into())?;
        Ok(channel)
    }

    pub(super) fn file_stream_channel(&mut self,stream:Value,output:bool)->Result<Value>{
        let channel=self.field(stream,"fileChannel");
        if channel!=Value::Null{return Ok(channel);}
        let file=self.field(stream,"file");
        if file==Value::Null{return Err(Fault::new("java/io/IOException","stream is not a file"));}
        if output{self.stream_flush(stream)?;}
        let option=if self.field(stream,"append").truth(){"APPEND"}else if output{"WRITE"}else{"READ"};
        let option=self.named("java/nio/file/StandardOpenOption",option)?;
        let options=self.list(vec![option])?;
        let channel=self.open_file_channel(file,options,FILE_CHANNEL)?;
        let position=if output{self.bytes(stream)?.len() as i32}else{self.field(stream,"cursor").int().unwrap_or_default()};
        self.put(channel,"cursor",Value::Int(position))?;
        self.put(stream,"fileChannel",channel)?;
        if output{self.put(stream,"destination",channel)?;}
        self.object_mut(stream)?.data=Data::Bytes(Vec::new());
        Ok(channel)
    }

    fn channel_stream(&self, channel:Value, write:bool) -> Result<Value> {
        let stream = self.field(channel,"stream");
        let stream = if stream == Value::Null {channel} else {stream};
        if self.field(stream,"closed").truth() {
            return Err(Fault::new("java/nio/channels/ClosedChannelException","channel closed"));
        }
        if write && !self.field(channel,"writable").truth() {
            return Err(Fault::new("java/nio/channels/NonWritableChannelException","read-only channel"));
        }
        if !write && !self.field(channel,"readable").truth() {
            return Err(Fault::new("java/nio/channels/NonReadableChannelException","write-only channel"));
        }
        Ok(stream)
    }

    fn native_file(&self,channel:Value)->Result<&fs::File>{
        let Data::File(file)=&self.object(channel)?.data else{
            return Err(Fault::new("java/nio/channels/ClosedChannelException","channel closed"));
        };
        Ok(file)
    }

    pub(super) fn channel_length(&self,channel:Value)->Result<usize>{
        if self.field(channel,"closed").truth(){return Err(Fault::new("java/nio/channels/ClosedChannelException","channel closed"));}
        if let Data::Bytes(data)=&self.object(channel)?.data{return Ok(data.len());}
        position(Value::Long(self.native_file(channel)?.metadata()?.len() as i64))
    }

    pub(super) fn write_channel(&mut self,channel:Value,at:Option<usize>,bytes:&[u8])->Result<()>{
        let target=self.channel_stream(channel,true)?;
        if target!=channel{return self.stream_write(target,bytes);}
        let pos=if self.field(target,"append").truth(){self.channel_length(channel)?}else{
            at.unwrap_or(self.field(target,"cursor").int()? as usize)
        };
        let end=pos.checked_add(bytes.len()).filter(|n|*n<=super::MAX_DOWNLOAD).ok_or_else(invalid_position)?;
        self.charge_write(bytes.len())?;
        let mut file=self.native_file(channel)?;
        file.seek(SeekFrom::Start(pos as u64))?;
        file.write_all(bytes)?;
        if at.is_none(){self.put(target,"cursor",Value::Int(end as i32))?;}
        Ok(())
    }

    pub(super) fn read_channel(&mut self,channel:Value,at:Option<usize>,count:usize)->Result<Vec<u8>>{
        let stream=self.channel_stream(channel,false)?;
        if self.field(stream,"entryPending").truth(){self.open_stream_entry(stream)?;}
        let start=at.unwrap_or(self.field(stream,"cursor").int().unwrap_or_default() as usize);
        let bytes=if matches!(self.object(stream)?.data,Data::File(_)){
            let mut file=self.native_file(stream)?;
            file.seek(SeekFrom::Start(start as u64))?;
            let mut result=Vec::new();
            file.take(count.min(MAX_TRANSFER) as u64).read_to_end(&mut result)?;
            result
        }else{
            let bytes=self.bytes(stream)?.get(start..).unwrap_or_default();
            bytes[..count.min(bytes.len())].to_vec()
        };
        self.charge(16+bytes.len()/32)?;
        if at.is_none(){self.put(stream,"cursor",Value::Int((start+bytes.len()) as i32))?;}
        Ok(bytes)
    }

    fn release_lock(&mut self,lock:Value)->Result<()>{
        let channel=self.field(lock,"channel");
        if self.field(channel,"lock")==lock{
            self.native_file(channel)?.unlock()?;
            self.put(channel,"lock",Value::Null)?;
        }
        Ok(())
    }

    fn lock_file(&mut self,channel:Value,args:&[Value],blocking:bool)->Result<Value>{
        let from=args.first().copied().unwrap_or(Value::Long(0)).long()?;
        let len=args.get(1).copied().unwrap_or(Value::Long(i64::MAX)).long()?;
        if from!=0||!matches!(len,0|i64::MAX){
            return Err(Fault::new("java/io/IOException","only whole-file locks are supported"));
        }
        let shared=args.get(2).is_some_and(|v|v.truth());
        if self.field(channel,"lock")!=Value::Null{
            return Err(Fault::new("java/nio/channels/OverlappingFileLockException","channel already locked"));
        }
        self.channel_stream(channel,!shared)?;
        let file=self.native_file(channel)?;
        match if shared{file.try_lock_shared()}else{file.try_lock()}{
            Ok(())=>(),
            Err(TryLockError::WouldBlock) if blocking=>return Err(self.wait_external(1)),
            Err(TryLockError::WouldBlock)=>return Ok(Value::Null),
            Err(TryLockError::Error(e))=>return Err(e.into()),
        }
        let lock=self.new_object(FILE_LOCK)?;
        self.put(lock,"channel",channel)?;
        self.put(lock,"shared",shared.into())?;
        self.put(channel,"lock",lock)?;
        Ok(lock)
    }

    pub(in crate::java) fn copy_channel(&mut self, input: Value, output:Value) -> Result<Value> {
        let stream = self.channel_stream(input,false)?;
        let data = self.remaining_bytes(stream)?;
        self.write_channel(output,None,&data)?;
        Ok(Value::Long(data.len() as i64))
    }

    fn transfer_buffer(&mut self, channel:Value, buffer:Value, at:Option<usize>, write:bool) -> Result<Value> {
        let array=self.field(buffer,"array");
        if !write&&self.field(buffer,"readonly").truth(){return Err(Fault::new("java/nio/ReadOnlyBufferException","read-only buffer"))}
        let offset=self.field(buffer,"offset").int().unwrap_or_default() as usize;
        let start = offset+self.field(buffer,"position").int()? as usize;
        let end = offset+self.field(buffer,"limit").int()? as usize;
        let bytes=self.bytes(array)?.get(start..end).ok_or_else(invalid_position)?;
        let count=if write {
            let source=bytes.to_vec();
            self.write_channel(channel,at,&source)?;
            source.len()
        } else {
            let src=self.read_channel(channel,at,end-start)?;
            if src.is_empty()&&start!=end{return Ok(Value::Int(-1));}
            let Data::Bytes(dest)=&mut self.object_mut(array)?.data else{return Err(invalid_position());};
            dest[start..start+src.len()].copy_from_slice(&src);
            src.len()
        };
        self.put(buffer,"position",Value::Int((start+count-offset) as i32))?;
        Ok(Value::Int(count as i32))
    }

    fn async_file_operation(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let handler=m.descriptor.ends_with("/CompletionHandler;)V");
        let (request,callback)=if handler{args.split_at(args.len().saturating_sub(2))}else{(args,&[][..])};
        let outcome=if m.name=="lock"{
            self.lock_file(this,request,true)
        }else{
            let at=position(arg(request,1)?)?;
            self.transfer_buffer(this,arg(request,0)?,Some(at),m.name=="write")
                .and_then(|count|self.boxed("java/lang/Integer",count))
        };
        if let [attachment,handler]=*callback{
            let (method,value)=match outcome{
                Ok(value)=>("completed",value),
                Err(fault)=>("failed",self.exception_object(fault)?),
            };
            let descriptor=if method=="failed"{"(Ljava/lang/Throwable;Ljava/lang/Object;)V"}else{"(Ljava/lang/Object;Ljava/lang/Object;)V"};
            self.virtual_call(handler,method,descriptor,&[value,attachment])?;
            return Ok(Value::Null);
        }
        let future=self.future()?;
        match outcome{
            Ok(value)=>self.finish_future(future,value,Value::Null)?,
            Err(fault)=>{
                let error=self.exception_object(fault)?;
                self.finish_future(future,Value::Null,error)?
            }
        };
        Ok(future)
    }

    pub(super) fn channels(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>> {
        use Value::{Int,Long,Null};
        let first=||arg(args,0);
        let result=match (m.class,m.name) {
            (FILES,"newByteChannel") | (FILE_CHANNEL,"open") => self.open_file_channel(first()?,arg(args,1)?,FILE_CHANNEL)?,
            (ASYNC,"open") => self.open_file_channel(first()?,arg(args,1)?,ASYNC)?,
            (CHANNELS,"newChannel") => {
                let input=m.result()=="Ljava/nio/channels/ReadableByteChannel;";
                let channel=self.new_object(if input {READABLE} else {WRITABLE})?;
                self.put(channel,"stream",first()?)?;
                self.put(channel,"readable",input.into())?;
                self.put(channel,"writable",(!input).into())?;
                channel
            }
            (CHANNELS,"newInputStream"|"newOutputStream") => self.channel_stream(first()?,m.name=="newOutputStream")?,
            (CHANNELS,"newWriter") => {
                let stream=self.channel_stream(first()?,true)?;
                let writer=self.allocate("java/io/OutputStreamWriter",Data::Bytes(Vec::new()))?;
                self.put(writer,"destination",stream)?;
                writer
            }
            (CHANNELS,"newReader") => {
                let stream=self.channel_stream(first()?,false)?;
                let charset=self.text(arg(args,1)?)?.to_owned();
                let bytes=if matches!(self.object(stream)?.data,Data::File(_)){self.read_channel(stream,None,MAX_TRANSFER)?}else{self.remaining_bytes(stream)?};
                let text=crate::java::charset::decode(&bytes,&charset)?.into_bytes();
                self.vm.heap.reserve(text.len())?;
                self.allocate("java/io/InputStreamReader",Data::Bytes(text))?
            }
            (FILE_LOCK,"release"|"close")=>{self.release_lock(this)?;Null}
            (FILE_LOCK,"channel"|"acquiredBy")=>self.field(this,"channel"),
            (FILE_LOCK,"isValid")=>(self.field(self.field(this,"channel"),"lock")==this).into(),
            (FILE_LOCK,"isShared")=>self.field(this,"shared"),
            (FILE_LOCK,"position")=>Long(0),
            (FILE_LOCK,"size")=>Long(i64::MAX),
            (_, "isOpen") => (!self.field(this,"closed").truth() && !self.field(self.field(this,"stream"),"closed").truth()).into(),
            (_, "close") => {
                let stream=self.field(this,"stream");
                let stream=if stream==Null {this} else {stream};
                if !self.field(stream,"closed").truth() {
                    let lock=self.field(stream,"lock");
                    if lock!=Null{self.release_lock(lock)?;}
                    self.stream_flush(stream)?;
                    self.put(stream,"closed",true.into())?;
                    self.object_mut(stream)?.data=Data::Bytes(Vec::new());
                    if self.field(stream,"deleteOnClose").truth(){
                        let path=self.file_path(self.field(stream,"file"))?;
                        fs::remove_file(path)?;
                    }
                }
                Null
            }
            _ if self.field(this,"closed").truth() => return Err(Fault::new("java/nio/channels/ClosedChannelException","channel closed")),
            (ASYNC,"read"|"write"|"lock") => return self.async_file_operation(m,this,args).map(Some),
            (_, "read"|"write") if m.descriptor.starts_with("(Ljava/nio/ByteBuffer;") =>
                self.transfer_buffer(this,first()?,args.get(1).copied().map(position).transpose()?,m.name=="write")?,
            (_, "position") if args.is_empty() => Long(self.field(this,"cursor").int()? as i64),
            (_, "position") => {
                self.put(this,"cursor",Int(position(first()?)? as i32))?;
                this
            }
            (FILE_CHANNEL,"transferFrom"|"transferTo")=>{
                let from=m.name=="transferFrom";
                let other=arg(args,if from{0}else{2})?;
                let start=position(arg(args,usize::from(from))?)?;
                let count=arg(args,1+usize::from(from))?.long()?;
                if count<0{return Err(invalid_position());}
                if start>self.channel_length(this)?{return Ok(Some(Long(0)));}
                let (src,dst)=if from{(other,this)}else{(this,other)};
                self.channel_stream(dst,true)?;
                let n=(count as usize).min(MAX_TRANSFER.saturating_sub(start));
                let bytes=self.read_channel(src,(!from).then_some(start),n)?;
                self.write_channel(dst,from.then_some(start),&bytes)?;
                Long(bytes.len() as i64)
            }
            (FILE_CHANNEL,"tryLock"|"lock")=>self.lock_file(this,args,m.name=="lock")?,
            (_, "size") => Long(self.channel_length(this)? as i64),
            (_, "truncate") => {
                self.channel_stream(this,true)?;
                let length=position(first()?)?;
                if length<self.channel_length(this)?{
                    self.charge_write(0)?;
                    self.native_file(this)?.set_len(length as u64)?;
                }
                self.put(this,"cursor",Int(self.field(this,"cursor").int()?.min(length as i32)))?;
                this
            }
            (_, "force") => {
                self.charge(2048)?;
                if first()?.truth(){self.native_file(this)?.sync_all()?;}else{self.native_file(this)?.sync_data()?;}
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
