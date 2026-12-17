use super::{Execution,Member,Value,Result,Fault,arg,bounds};

pub(super) const INPUT:&str="io/netty/buffer/ByteBufInputStream";
pub(super) const OUTPUT:&str="io/netty/buffer/ByteBufOutputStream";

impl Execution<'_>{
    pub(in crate::java) fn unread_slice(&self,stream:Value,cursor:usize)->Result<&[u8]>{
        let source=self.field(stream,"bufferSource");
        if source==Value::Null{return Ok(self.bytes(stream)?.get(cursor..).unwrap_or_default());}
        let (_,buffer)=self.buffer_handle(source)?;
        let end=self.field(stream,"bufferEnd").int()? as usize;
        self.buffer_region(buffer,buffer.reader,end.min(buffer.writer).saturating_sub(buffer.reader))
    }

    pub(in crate::java) fn advance_stream(&mut self,stream:Value,cursor:usize,consumed:usize)->Result<()>{
        let source=self.field(stream,"bufferSource");
        if source==Value::Null{return self.put(stream,"cursor",Value::Int((cursor+consumed) as i32));}
        let (handle,mut buffer)=self.buffer_handle(source)?;
        buffer.reader=buffer.reader.checked_add(consumed).filter(|&next|next<=buffer.writer).ok_or_else(bounds)?;
        self.buffer_indices(handle,buffer)
    }

    pub(in crate::java) fn netty_stream(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let result=match m.name{
            "<init>"=>{
                let source=arg(args,0)?;
                let (handle,mut buffer)=self.buffer_handle(source)?;
                if m.class==INPUT{
                    let release=if m.descriptor.ends_with("Z)V"){args.last().is_some_and(|v|v.truth())}else{false};
                    let length=if m.descriptor.contains(";I"){arg(args,1)?.int()?}else{buffer.readable() as i32};
                    if length<0||length as usize>buffer.readable(){
                        if release{self.release_packet(source)?;}
                        return Err(Fault::new("java/lang/IndexOutOfBoundsException","length outside readable buffer"));
                    }
                    self.put(this,"bufferSource",source)?;
                    self.put(this,"bufferStart",Int(buffer.reader as i32))?;
                    self.put(this,"bufferEnd",Int(buffer.reader as i32+length))?;
                    self.put(this,"releaseOnClose",release.into())?;
                    buffer.reader_mark=buffer.reader;
                    self.buffer_indices(handle,buffer)?;
                }else{
                    self.put(this,"bufferTarget",source)?;
                    self.put(this,"bufferStart",Int(buffer.writer as i32))?;
                }
                Null
            }
            "close"=>{
                if self.field(this,"releaseOnClose").truth(){
                    self.put(this,"releaseOnClose",false.into())?;
                    self.release_packet(self.field(this,"bufferSource"))?;
                }
                Null
            }
            "flush"=>Null,
            "markSupported"=>true.into(),
            "mark"|"reset"=>{
                let (handle,mut buffer)=self.buffer_handle(self.field(this,"bufferSource"))?;
                if m.name=="mark"{buffer.reader_mark=buffer.reader;}else{
                    if buffer.reader_mark>buffer.writer{return Err(bounds());}
                    buffer.reader=buffer.reader_mark;
                }
                self.buffer_indices(handle,buffer)?;
                Null
            }
            "buffer"=>self.field(this,if m.class==INPUT{"bufferSource"}else{"bufferTarget"}),
            "readBytes"|"writtenBytes" if args.is_empty()=>{
                let cursor=if m.name=="readBytes"{self.buffer_handle(self.field(this,"bufferSource"))?.1.reader}
                    else{self.buffer_handle(self.field(this,"bufferTarget"))?.1.writer};
                Int(cursor as i32-self.field(this,"bufferStart").int()?)
            }
            "read"|"readLine"|"available"|"readAllBytes"|"skip"|"skipBytes"=>self.read_stream(m,this,args)?,
            "write"=>return self.io(Member::new("java/io/OutputStream",m.name,m.descriptor),this,args),
            name if name.starts_with("read")||name.starts_with("write")=>return self.data_stream(m,this,args),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
