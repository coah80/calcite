use super::{Buffer,BUF,REGISTRY,FRIENDLY,UTIL,COUNTS,UNPOOLED,UNPOOLED_ALLOC,POOL,ALLOC,LIMIT,index,bounds};
use crate::java::{arg,binary,charset};
use crate::vm::{Data,Execution,Member,Value,Fault,Result};

impl Execution<'_>{
    pub(crate) fn write_packet_bytes(&mut self,value:Value,bytes:&[u8])->Result<()>{
        let (handle,mut buffer)=self.buffer_handle(value)?;
        self.write_buffer_at(&mut buffer,None,bytes)?;
        self.buffer_indices(handle,buffer)
    }

    pub(crate) fn read_packet<T>(&mut self,value:Value,decode:impl FnOnce(&mut calcite_protocol::Reader<'_>)->Result<T>)->Result<T>{
        let (handle,mut buffer)=self.buffer_handle(value)?;
        let data=self.buffer_region(buffer,buffer.reader,buffer.readable())?;
        let mut reader=calcite_protocol::Reader::new(data);
        let result=decode(&mut reader)?;
        buffer.reader=buffer.writer-reader.remaining();
        self.buffer_indices(handle,buffer)?;
        Ok(result)
    }

    fn write_buffer_at(&mut self,buffer:&mut Buffer,position:Option<usize>,data:&[u8])->Result<()>{
        if position.is_none(){self.ensure_space(buffer,data.len())?;}
        if buffer.read_only{return Err(Fault::new("java/nio/ReadOnlyBufferException","read-only buffer"));}
        let start=position.unwrap_or(buffer.writer);
        let range=buffer.range(start,data.len(),self.capacity(*buffer)?)?;
        let array=self.buffer_array(*buffer)?;
        self.write_slice(array,range.start,data)?;
        if position.is_none(){buffer.writer+=data.len();}
        Ok(())
    }

    fn write_bytes_from(&mut self,buffer:&mut Buffer,position:Option<usize>,args:&[Value])->Result<()>{
        let input=arg(args,0)?;
        if self.vm.heap.class(input)?=="java/nio/ByteBuffer"{
            let bytes=self.buffer_segment(input)?.to_vec();
            self.write_buffer_at(buffer,position,&bytes)?;
            self.put(input,"position",self.field(input,"limit"))
        }else if self.vm.heap.class(input)?=="[B"{
            let data=self.bytes(input)?;
            let start=args.get(1).map_or(Ok(0),|&v|index(v))?;
            let n=args.get(2).map_or(Ok(data.len()),|&v|index(v))?;
            let bytes=data.get(start..start.saturating_add(n)).ok_or_else(bounds)?.to_vec();
            self.write_buffer_at(buffer,position,&bytes)
        }else{
            let (handle,mut src)=self.buffer_handle(input)?;
            let (start,n)=match args{
                [_]=>(src.reader,src.readable()),
                [_,n]=>(src.reader,index(*n)?),
                [_,start,n]=>(index(*start)?,index(*n)?),
                _=>return Err(bounds())
            };
            if args.len()<3&&n>src.readable(){return Err(bounds());}
            let bytes=self.buffer_region(src,start,n)?.to_vec();
            self.write_buffer_at(buffer,position,&bytes)?;
            if args.len()<3{
                src.reader+=n;
                self.buffer_indices(handle,src)?;
            }
            Ok(())
        }
    }

    fn transfer_read(&mut self,buffer:&mut Buffer,position:Option<usize>,this:Value,args:&[Value])->Result<Value>{
        let start=position.unwrap_or(buffer.reader);
        let target=arg(args,0)?;
        let available=if position.is_some(){self.capacity(*buffer)?}else{buffer.writer};
        let (n,object)=if let Value::Int(_)=target{
            let n=index(target)?;
            buffer.range(start,n,available)?;
            let bytes=self.buffer_region(*buffer,start,n)?.to_vec();
            (n,self.byte_buf(bytes)?)
        }else if self.vm.heap.class(target)?=="java/nio/ByteBuffer"{
            let n=self.buffer_segment(target)?.len();
            buffer.range(start,n,available)?;
            let bytes=self.buffer_region(*buffer,start,n)?.to_vec();
            let source=self.allocate("[B",Data::Bytes(bytes))?;
            self.byte_buffer(Member::new("java/nio/ByteBuffer","put","([B)Ljava/nio/ByteBuffer;"),target,&[source])?;
            (n,this)
        }else if self.vm.heap.class(target)?=="[B"{
            let offset=args.get(1).map_or(Ok(0),|&v|index(v))?;
            let n=args.get(2).map_or(Ok(self.bytes(target)?.len()),|&v|index(v))?;
            buffer.range(start,n,available)?;
            let bytes=self.buffer_region(*buffer,start,n)?.to_vec();
            self.write_slice(target,offset,&bytes)?;
            (n,this)
        }else{
            let (handle,mut dest)=self.buffer_handle(target)?;
            let (offset,n)=match args{
                [_]=>(None,self.capacity(dest)?.saturating_sub(dest.writer)),
                [_,n]=>(None,index(*n)?),
                [_,offset,n]=>(Some(index(*offset)?),index(*n)?),
                _=>return Err(bounds())
            };
            buffer.range(start,n,available)?;
            let bytes=self.buffer_region(*buffer,start,n)?.to_vec();
            self.write_buffer_at(&mut dest,offset,&bytes)?;
            self.buffer_indices(handle,dest)?;
            (n,this)
        };
        if position.is_none(){buffer.reader+=n;}
        Ok(object)
    }

    fn netty_number(&mut self,buffer:&mut Buffer,this:Value,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let Some((action,kind))=["read","get","write","set"].into_iter().find_map(|verb|m.name.strip_prefix(verb).map(|kind|(verb,kind)))else{return Ok(None)};
        let little=kind.ends_with("LE")||self.field(this,"littleEndian").truth();
        let kind=kind.strip_suffix("LE").unwrap_or(kind);
        let Some(width)=binary::width(kind).filter(|_|!kind.is_empty())else{return Ok(None)};
        let mut data=[0u8;8];
        let value=match action{
            "read"|"get"=>{
                let cursor=if action=="read"{
                    if buffer.readable()<width{return Err(bounds());}
                    buffer.reader
                }else{index(arg(args,0)?)?};
                let bytes=&mut data[..width];
                bytes.copy_from_slice(self.buffer_region(*buffer,cursor,width)?);
                if little{bytes.reverse();}
                let value=binary::decode_number(kind,bytes)?;
                if action=="read"{buffer.reader+=width;}
                value
            }
            _=>{
                let position=if action=="set"{Some(index(arg(args,0)?)?)}else{None};
                let len=binary::encode_number_into(kind,arg(args,usize::from(position.is_some()))?,&mut data)?;
                let bytes=&mut data[..len];
                if little{bytes.reverse();}
                self.write_buffer_at(buffer,position,bytes)?;
                this
            }
        };
        Ok(Some(value))
    }

    fn game_buffer(&mut self,buffer:&mut Buffer,this:Value,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let mut output=Vec::new();
        let first=||arg(args,0);
        match m.name{
            "readVarInt"|"readVarLong"|"readUtf"|"readUUID"=>{
                let data=self.buffer_region(*buffer,buffer.reader,buffer.readable())?;
                let mut reader=calcite_protocol::Reader::new(data);
                let value=match m.name{
                    "readVarInt"=>Value::Int(reader.varint().map_err(|_|bounds())?),
                    "readVarLong"=>Value::Long(reader.varlong().map_err(|_|bounds())?),
                    "readUUID"=>{
                        let bytes=reader.bytes(16).map_err(|_|bounds())?;
                        let id=u128::from_be_bytes(bytes.try_into().map_err(|_|bounds())?);
                        buffer.reader=buffer.writer-reader.remaining();
                        return self.uuid(id).map(Some)
                    }
                    _=>{
                        let max=args.first().map_or(Ok(32767),|&v|index(v))?;
                        let text=reader.utf(max.min(LIMIT)).map_err(|_|bounds())?;
                        buffer.reader=buffer.writer-reader.remaining();
                        return self.string(text).map(Some)
                    }
                };
                buffer.reader=buffer.writer-reader.remaining();
                return Ok(Some(value))
            }
            "writeVarInt"=>calcite_protocol::write_varint(&mut output,first()?.int()?),
            "writeVarLong"=>calcite_protocol::write_varlong(&mut output,first()?.long()?),
            "writeUUID"=>output.extend_from_slice(&self.id(first()?)?.to_be_bytes()),
            "writeUtf"=>{
                let max=args.get(1).map_or(Ok(32767),|&v|index(v))?;
                calcite_protocol::write_utf(&mut output,self.text(first()?)?,max.min(LIMIT)).map_err(|_|bounds())?;
            }
            _=>return Ok(None)
        }
        self.write_buffer_at(buffer,None,&output)?;
        Ok(Some(this))
    }

    pub(in crate::java) fn netty_buffer(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        if m.class==super::FIXED_RECV||matches!(self.vm.heap.class(this).ok(),Some(super::FIXED_RECV|super::RECV_HANDLE)){
            let size=self.field(this,"bufferSize");
            return Ok(Some(match m.name{
                "<init>"=>{
                    let size=arg(args,0)?;
                    if size.int()?<=0{return Err(Fault::new("java/lang/IllegalArgumentException","bufferSize must be positive"));}
                    self.put(this,"bufferSize",size)?;
                    Null
                }
                "maxMessagesPerRead" if args.is_empty()=>self.object(this)?.get("maxMessagesPerRead").unwrap_or(Int(1)),
                "maxMessagesPerRead"=>{
                    let max=arg(args,0)?;
                    if max.int()?<=0{return Err(Fault::new("java/lang/IllegalArgumentException","maxMessagesPerRead must be positive"));}
                    self.put(this,"maxMessagesPerRead",max)?;
                    this
                }
                "newHandle"=>{
                    let handle=self.new_object(super::RECV_HANDLE)?;
                    self.put(handle,"bufferSize",size)?;
                    handle
                }
                "guess"=>size,
                "allocate"=>self.virtual_call(arg(args,0)?,"ioBuffer","(I)Lio/netty/buffer/ByteBuf;",&[size])?,
                _=>return Ok(None),
            }));
        }
        if m.class==BUF && m.name=="<init>" && m.descriptor=="()V" {return Ok(Some(Null));}
        if m.name=="alloc"&&m.class.starts_with("io/netty/channel/"){return self.named(POOL,"DEFAULT").map(Some);}
        if self.vm.heap.class(this).ok()==Some(super::PREFERRED){
            match m.name{
                "<init>"|"updateAllocator"=>{
                    let allocator=if m.name=="<init>"{Null}else{arg(args,0)?};
                    self.put(this,"allocator",allocator)?;
                    return Ok(Some(Null));
                }
                _=>{
                    let name=match m.name{
                        "buffer"|"ioBuffer"=>"directBuffer",
                        "compositeBuffer"=>"compositeDirectBuffer",
                        name=>name,
                    };
                    let allocator=self.field(this,"allocator");
                    return self.virtual_call(allocator,name,m.descriptor,args).map(Some);
                }
            }
        }
        if matches!(m.class,UNPOOLED|ALLOC|POOL|UNPOOLED_ALLOC){
            if matches!(m.class,POOL|UNPOOLED_ALLOC)&&m.name=="<init>"&&matches!(m.descriptor,"()V"|"(Z)V"){
                self.put(this,"preferDirect",args.first().copied().unwrap_or(false.into()))?;
                return Ok(Some(Null));
            }
            if m.name=="isDirectBufferPooled"{return Ok(Some((self.vm.heap.class(this)?==POOL).into()));}
            let direct=self.field(this,"preferDirect").truth();
            let name=match m.name{
                "buffer" if direct=>"directBuffer",
                "compositeBuffer" if direct=>"compositeDirectBuffer",
                name=>name,
            };
            return self.make_buffer(Member::new(m.class,name,m.descriptor),args);
        }
        if m.class==REGISTRY&&m.name=="decorator"{
            let function=self.new_object("java/util/function/Function")?;
            self.put(function,"registryDecorator",arg(args,0)?)?;
            return Ok(Some(function));
        }
        if matches!(m.class,REGISTRY|FRIENDLY)&&m.name=="<init>"{
            let (handle,_)=self.buffer_handle(arg(args,0)?)?;
            self.put(this,"byteBuf",handle)?;
            if m.class==REGISTRY{self.put(this,"registry",arg(args,1)?)?;}
            return Ok(Some(Null))
        }
        if m.class==REGISTRY&&m.name=="registryAccess"{return Ok(Some(self.field(this,"registry")));}
        let (this,args)=if matches!(m.class,COUNTS|UTIL)&&this==Null{(arg(args,0)?,&args[1..])}else{(this,args)};
        if m.class==UTIL&&m.name=="utf8MaxBytes"{
            let n=if let Int(n)=this{n}else{self.virtual_call(this,"length","()I",&[])?.int()?};
            return Ok(Some(Int(n.wrapping_mul(3))));
        }
        if m.class==UTIL&&m.name=="utf8Bytes"&&args.is_empty(){
            if this==Null{return Err(Fault::null());}
            let length=if let Ok(text)=self.text(this){text.len()}else{self.describe(this,"")?.len()};
            return Ok(Some(Int(length as i32)));
        }
        if m.class==super::ABSTRACT&&m.name=="<init>"{
            self.put(this,"refCnt",Int(1))?;
            return Ok(Some(Null));
        }
        if self.field(this,"refCnt")!=Null&&matches!(m.class,super::ABSTRACT|super::COUNTED|COUNTS){
            return Ok(Some(match m.name{
                "refCnt"=>self.field(this,"refCnt"),
                "setRefCnt"=>{self.put(this,"refCnt",arg(args,0)?)?;Null}
                "touch"=>{
                    if args.is_empty(){self.virtual_call(this,"touch","(Ljava/lang/Object;)Lio/netty/util/ReferenceCounted;",&[Null])?;}
                    this
                }
                "retain"|"release"|"safeRelease"=>{
                    let retain=m.name=="retain";
                    let release=self.change_count(this,args.first().map_or(Ok(1),|v|v.int())?,retain)?;
                    if release{self.virtual_call(this,"deallocate","()V",&[])?;}
                    if retain{this}else{release.into()}
                }
                _=>return Ok(None)
            }));
        }
        let (handle,mut buffer)=match self.buffer_handle(this){
            Ok(info)=>info,
            Err(_) if m.class==COUNTS&&self.is_instance(this,super::COUNTED)?=>{
                let name=if m.name=="safeRelease"{"release"}else{m.name};
                let descriptor=match (name,args.len()){
                    ("release",0)=>"()Z",
                    ("release",_)=>"(I)Z",
                    ("refCnt",_)=>"()I",
                    ("retain",0)=>"()Lio/netty/util/ReferenceCounted;",
                    ("retain",_)=>"(I)Lio/netty/util/ReferenceCounted;",
                    ("touch",0)=>"()Lio/netty/util/ReferenceCounted;",
                    ("touch",_)=>"(Ljava/lang/Object;)Lio/netty/util/ReferenceCounted;",
                    _=>return Ok(None)
                };
                return self.virtual_call(this,name,descriptor,args).map(Some);
            }
            Err(_) if m.class==COUNTS=>return Ok(Some(match m.name{"release"=>false.into(),"refCnt"=>Int(-1),_=>this})),
            Err(_) if m.class==UTIL=>return Ok(None),
            Err(error)=>return Err(error)
        };
        if m.name=="refCnt"{return Ok(Some(if buffer.immortal{Int(1)}else{self.field(buffer.storage,"refCnt")}));}
        let capacity=self.capacity(buffer)?;
        if capacity<buffer.writer{return Err(bounds());}
        let first=||arg(args,0);
        let n=||index(first()?);
        let value=match m.name{
            "addComponent" if args.len()==1||m.descriptor.starts_with("(ZL")=>{
                let component=*args.last().ok_or_else(bounds)?;
                let (_,part)=self.buffer_handle(component)?;
                if part.storage==buffer.storage{return Err(bounds());}
                let bytes=self.packet_contents(component)?.to_vec();
                let size=capacity.checked_add(bytes.len()).ok_or_else(bounds)?;
                self.buffer_capacity(&mut buffer,size)?;
                self.write_buffer_at(&mut buffer,Some(capacity),&bytes)?;
                if args.len()==2&&first()?.truth(){buffer.writer+=bytes.len();}
                let components=self.field(buffer.storage,"components");
                self.vm.heap.append_element(components,component)?;
                this
            }
            "numComponents"=>Int(self.vm.heap.values(self.field(buffer.storage,"components"))?.len() as i32),
            "maxNumComponents"=>self.field(buffer.storage,"maxComponents"),
            "alloc"=>self.named(POOL,"DEFAULT")?,
            "equals" if m.class==UTIL&&args.len()==4=>{
                let (_,other)=self.buffer_handle(args[1])?;
                let left=index(args[0])?;
                let right=index(args[2])?;
                let count=index(args[3])?;
                self.charge(1+count.min(buffer.writer)/8)?;
                (left.saturating_add(count)<=buffer.writer&&right.saturating_add(count)<=other.writer
                    &&self.buffer_region(buffer,left,count)?==self.buffer_region(other,right,count)?).into()
            }
            "equals"=>{
                if let Ok((_,other))=self.buffer_handle(first()?){
                    self.charge(1+buffer.readable().min(other.readable())/8)?;
                    (self.buffer_region(buffer,buffer.reader,buffer.readable())?==
                        self.buffer_region(other,other.reader,other.readable())?).into()
                }else{false.into()}
            }
            "isDirect"=>buffer.direct.into(),
            "isContiguous"=>true.into(),
            "order" if args.is_empty()=>{
                let name=if self.field(this,"littleEndian").truth(){"LITTLE_ENDIAN"}else{"BIG_ENDIAN"};
                self.named("java/nio/ByteOrder",name)?
            }
            "order"=>{
                let little=self.text(first()?)?=="LITTLE_ENDIAN";
                if little==self.field(this,"littleEndian").truth(){this}
                else if !little{handle}
                else{
                    let view=self.allocate(BUF,Data::Empty)?;
                    self.put(view,"byteBuf",handle)?;
                    self.put(view,"littleEndian",true.into())?;
                    view
                }
            }
            "nioBufferCount"=>Int(1),
            "nioBuffer"|"internalNioBuffer"|"nioBuffers"=>{
                let (start,length)=match args{
                    []=>(buffer.reader,buffer.readable()),
                    [offset,size]=>(index(*offset)?,index(*size)?),
                    _=>return Err(bounds()),
                };
                let range=buffer.range(start,length,capacity)?;
                let array=self.buffer_array(buffer)?;
                let view=self.byte_buffer(Member::new("java/nio/ByteBuffer","wrap","([BII)Ljava/nio/ByteBuffer;"),Null,
                    &[array,Int(range.start as i32),Int(length as i32)])?.ok_or_else(bounds)?;
                if m.name!="internalNioBuffer"{
                    self.put(view,"offset",Int(range.start as i32))?;
                    self.put(view,"capacity",Int(length as i32))?;
                    self.put(view,"position",Int(0))?;
                    self.put(view,"limit",Int(length as i32))?;
                }
                self.put(view,"direct",buffer.direct.into())?;
                self.put(view,"readonly",buffer.read_only.into())?;
                self.put(view,"little",self.field(this,"littleEndian"))?;
                if m.name=="nioBuffers"{self.allocate("[Ljava/nio/ByteBuffer;",Data::Values(vec![view]))?}else{view}
            }
            "isReadOnly"=>buffer.read_only.into(),
            "hasArray"=>(!buffer.direct&&!buffer.read_only).into(),
            "array"|"arrayOffset" if buffer.direct=>return Err(Fault::new("java/lang/UnsupportedOperationException","direct buffer has no backing array")),
            "array"|"arrayOffset" if buffer.read_only=>return Err(Fault::new("java/nio/ReadOnlyBufferException","read-only buffer")),
            "arrayOffset"=>Int(buffer.offset as i32),
            "array"=>self.buffer_array(buffer)?,
            "capacity" if args.is_empty()=>Int(capacity as i32),
            "capacity"=>{self.buffer_capacity(&mut buffer,n()?)?;this}
            "maxCapacity"=>Int(buffer.maximum as i32),
            "readableBytes"=>Int(buffer.readable() as i32),
            "writableBytes"=>Int((capacity-buffer.writer) as i32),
            "maxWritableBytes"=>Int((buffer.maximum-buffer.writer) as i32),
            "readerIndex" if args.is_empty()=>Int(buffer.reader as i32),
            "writerIndex" if args.is_empty()=>Int(buffer.writer as i32),
            "readerIndex"=>{buffer.set_indices(n()?,buffer.writer,capacity)?;this}
            "writerIndex"=>{buffer.set_indices(buffer.reader,n()?,capacity)?;this}
            "setIndex"=>{buffer.set_indices(n()?,index(arg(args,1)?)?,capacity)?;this}
            "isReadable"|"isWritable"=>{
                let required=args.first().map_or(Ok(1),|&v|index(v))?;
                if m.name=="isReadable"{(buffer.readable()>=required).into()}
                else{(!buffer.read_only&&capacity-buffer.writer>=required).into()}
            }
            "skipBytes"=>{buffer.set_indices(buffer.reader+n()?,buffer.writer,capacity)?;this}
            "markReaderIndex"=>{buffer.reader_mark=buffer.reader;this}
            "resetReaderIndex"=>{buffer.set_indices(buffer.reader_mark,buffer.writer,capacity)?;this}
            "markWriterIndex"=>{buffer.writer_mark=buffer.writer;this}
            "resetWriterIndex"=>{buffer.set_indices(buffer.reader,buffer.writer_mark,capacity)?;this}
            "clear"=>{buffer.reader=0;buffer.writer=0;this}
            "ensureWritable" if args.len()==1=>{self.ensure_space(&mut buffer,n()?)?;this}
            "slice"|"retainedSlice"|"readSlice"|"readRetainedSlice"|"duplicate"|"retainedDuplicate"|"asReadOnly"=>self.buffer_view(&mut buffer,m.name,args)?,
            "retain"|"release"|"safeRelease"=>{
                let amount=args.first().map_or(Ok(1),|v|v.int())?;
                let released=self.adjust_references(buffer,amount,m.name=="retain")?;
                if m.name=="retain"{this}else{released.into()}
            }
            "touch"=>this,
            "readBytes"=>self.transfer_read(&mut buffer,None,this,args)?,
            "getBytes" if m.class!=UTIL=>self.transfer_read(&mut buffer,Some(n()?),this,&args[1..])?,
            "writeBytes"|"setBytes"=>{
                let position=if m.name=="setBytes"{Some(n()?)}else{None};
                self.write_bytes_from(&mut buffer,position,&args[usize::from(position.is_some())..])?;
                this
            }
            "writeUtf8"|"writeCharSequence"|"setCharSequence"=>{
                let position=if m.name=="setCharSequence"{Some(n()?)}else{None};
                let offset=usize::from(position.is_some());
                let text=self.describe(arg(args,offset)?,"")?;
                let bytes=if m.name=="writeUtf8"{text.into_bytes()}else{charset::encode(&text,self.text(arg(args,offset+1)?)?)?};
                self.write_buffer_at(&mut buffer,position,&bytes)?;
                Int(bytes.len() as i32)
            }
            "copy"|"getBytes"|"hexDump"|"toString"|"readCharSequence"|"getCharSequence"=>{
                let (start,count)=if m.name=="readCharSequence"{
                    let start=buffer.reader;
                    let count=n()?;
                    buffer.set_indices(start+count,buffer.writer,capacity)?;
                    (start,count)
                }else if args.len()>=2{(n()?,index(arg(args,1)?)?)}else{(buffer.reader,buffer.readable())};
                let bytes=self.buffer_region(buffer,start,count)?.to_vec();
                match m.name{
                    "copy"=>self.byte_buf(bytes)?,
                    "getBytes"=>self.allocate("[B",Data::Bytes(bytes))?,
                    "hexDump"=>self.string(bytes.iter().map(|b|format!("{b:02x}")).collect::<String>())?,
                    _ if args.is_empty()=>self.string(format!("ByteBuf(ridx: {}, widx: {}, cap: {capacity})",buffer.reader,buffer.writer))?,
                    _=>self.string(charset::decode(&bytes,self.text(*args.last().ok_or_else(bounds)?)?)?)?
                }
            }
            "writeZero"=>{
                let count=n()?;
                self.ensure_space(&mut buffer,count)?;
                self.write_buffer_at(&mut buffer,None,&vec![0;count])?;
                this
            }
            _=>{
                if let Some(value)=self.netty_number(&mut buffer,this,m,args)?{value}
                else if matches!(m.class,FRIENDLY|REGISTRY|BUF)&&let Some(value)=self.game_buffer(&mut buffer,this,m,args)?{value}
                else{return Ok(None)}
            }
        };
        self.buffer_indices(handle,buffer)?;
        Ok(Some(value))
    }
}
