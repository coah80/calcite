mod matcher;
pub(super) mod pool;
mod transfer;
mod streams;
pub(super) fn is_stream(class:&str)->bool{matches!(class,streams::INPUT|streams::OUTPUT)}

use super::{arg,charset};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const COMPOSITE:&str="io/netty/buffer/CompositeByteBuf";
const BUF:&str="io/netty/buffer/ByteBuf";
const PREFERRED:&str="io/netty/channel/unix/PreferredDirectByteBufAllocator";
const FIXED_RECV:&str="io/netty/channel/FixedRecvByteBufAllocator";
const RECV_HANDLE:&str="io/netty/channel/FixedRecvByteBufAllocator$HandleImpl";
const ALLOC:&str="io/netty/buffer/ByteBufAllocator";
const POOL:&str="io/netty/buffer/PooledByteBufAllocator";
const UNPOOLED_ALLOC:&str="io/netty/buffer/UnpooledByteBufAllocator";
const UNPOOLED:&str="io/netty/buffer/Unpooled";
const UTIL:&str="io/netty/buffer/ByteBufUtil";
const ABSTRACT:&str="io/netty/util/AbstractReferenceCounted";
const COUNTED:&str="io/netty/util/ReferenceCounted";
const COUNTS:&str="io/netty/util/ReferenceCountUtil";
const FRIENDLY:&str="net/minecraft/network/FriendlyByteBuf";
pub(super) const REGISTRY:&str="net/minecraft/network/RegistryFriendlyByteBuf";
const LIMIT:usize=64<<20;

pub(super) fn native(class:&str)->bool{
    class==matcher::MATCHER||pool::native(class)||is_stream(class)||matches!(class,FIXED_RECV|RECV_HANDLE|"io/netty/channel/MaxMessagesRecvByteBufAllocator"|"io/netty/channel/DefaultMaxMessagesRecvByteBufAllocator"|"io/netty/channel/RecvByteBufAllocator"|"io/netty/channel/RecvByteBufAllocator$Handle"|"io/netty/channel/RecvByteBufAllocator$ExtendedHandle"|COMPOSITE|BUF|ALLOC|PREFERRED|POOL|UNPOOLED_ALLOC|UNPOOLED|UTIL|ABSTRACT|COUNTED|COUNTS|FRIENDLY|REGISTRY)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),(FIXED_RECV,"io/netty/channel/RecvByteBufAllocator"|"io/netty/channel/MaxMessagesRecvByteBufAllocator"|"io/netty/channel/DefaultMaxMessagesRecvByteBufAllocator")|
        (RECV_HANDLE,"io/netty/channel/RecvByteBufAllocator$Handle"|"io/netty/channel/RecvByteBufAllocator$ExtendedHandle")|
        (streams::INPUT,"java/io/InputStream"|"java/io/DataInput"|"java/io/Closeable"|"java/lang/AutoCloseable")|
        (streams::OUTPUT,"java/io/OutputStream"|"java/io/DataOutput"|"java/io/Closeable"|"java/lang/AutoCloseable"|"java/io/Flushable")|
        (POOL|UNPOOLED_ALLOC|PREFERRED,ALLOC)|(REGISTRY,FRIENDLY)|(FRIENDLY|REGISTRY,BUF)|
        (ABSTRACT,COUNTED)|(COMPOSITE,BUF)|(COMPOSITE|BUF|FRIENDLY|REGISTRY,COUNTED|"java/lang/Comparable"))
}

fn bounds()->Fault{Fault::new("java/lang/IndexOutOfBoundsException","buffer range exceeds available bytes")}
fn released()->Fault{Fault::new("io/netty/util/IllegalReferenceCountException","invalid reference count")}

fn index(value:Value)->Result<usize>{usize::try_from(value.int()?).map_err(|_|bounds())}

#[derive(Clone,Copy,Debug,Default)]
pub(crate) struct Buffer{
    pub(crate) storage:Value,
    offset:usize,
    limit:Option<usize>,
    maximum:usize,
    reader:usize,
    writer:usize,
    reader_mark:usize,
    writer_mark:usize,
    direct:bool,
    read_only:bool,
    immortal:bool,
}

impl Buffer{
    fn readable(self)->usize{self.writer-self.reader}

    fn range(self,start:usize,n:usize,end:usize)->Result<std::ops::Range<usize>>{
        let right=start.checked_add(n).filter(|&right|right<=end).ok_or_else(bounds)?;
        Ok(self.offset+start..self.offset+right)
    }

    fn set_indices(&mut self,reader:usize,writer:usize,capacity:usize)->Result<()>{
        if reader>writer||writer>capacity{return Err(bounds());}
        self.reader=reader;
        self.writer=writer;
        Ok(())
    }
}

impl Execution<'_>{
    fn wrap_array(&mut self,array:Value,writer:usize,maximum:usize)->Result<Value>{
        let capacity=self.bytes(array)?.len();
        if capacity>maximum||writer>capacity||capacity>LIMIT{return Err(bounds());}
        let storage=self.new_object(COUNTED)?;
        self.put(storage,"array",array)?;
        self.put(storage,"refCnt",Value::Int(1))?;
        let buffer=Buffer{storage,writer,maximum,..Default::default()};
        self.allocate(BUF,Data::Buffer(Box::new(buffer)))
    }

    pub(crate) fn byte_buf(&mut self,bytes:Vec<u8>)->Result<Value>{
        let size=bytes.len();
        let array=self.allocate("[B",Data::Bytes(bytes))?;
        self.wrap_array(array,size,i32::MAX as usize)
    }

    pub(crate) fn packet_contents(&self,value:Value)->Result<&[u8]>{
        let (_,buffer)=self.buffer_handle(value)?;
        self.buffer_region(buffer,buffer.reader,buffer.readable())
    }

    pub(crate) fn release_packet(&mut self,value:Value)->Result<()>{
        if let Ok((_,buffer))=self.buffer_handle(value){
            self.adjust_references(buffer,1,false)?;
        }else if self.is_instance(value,COUNTED)?{
            self.virtual_call(value,"release","()Z",&[])?;
        }
        Ok(())
    }

    fn buffer_handle(&self,value:Value)->Result<(Value,Buffer)>{
        let source=self.field(value,"byteBuf");
        let handle=if source==Value::Null{value}else{source};
        if let Data::Buffer(buffer)=&self.object(handle)?.data{Ok((handle,**buffer))}
        else{Err(Fault::new("java/lang/IllegalArgumentException","expected a ByteBuf"))}
    }

    fn buffer_indices(&mut self,handle:Value,buffer:Buffer)->Result<()>{
        let Data::Buffer(slot)=&mut self.object_mut(handle)?.data else{return Err(bounds())};
        **slot=buffer;
        Ok(())
    }

    fn buffer_array(&self,buffer:Buffer)->Result<Value>{
        if !buffer.immortal&&self.field(buffer.storage,"refCnt").int()?<=0{return Err(released());}
        Ok(self.field(buffer.storage,"array"))
    }

    fn capacity(&self,buffer:Buffer)->Result<usize>{
        let length=self.bytes(self.buffer_array(buffer)?)?.len().saturating_sub(buffer.offset);
        Ok(buffer.limit.map_or(length,|n|n.min(length)))
    }

    fn buffer_region(&self,buffer:Buffer,start:usize,n:usize)->Result<&[u8]>{
        let array=self.buffer_array(buffer)?;
        let range=buffer.range(start,n,self.capacity(buffer)?)?;
        self.bytes(array)?.get(range).ok_or_else(bounds)
    }

    fn buffer_capacity(&mut self,buffer:&mut Buffer,size:usize)->Result<()>{
        if size>buffer.maximum||size>LIMIT||buffer.read_only||buffer.limit.is_some(){return Err(bounds());}
        let old=self.bytes(self.buffer_array(*buffer)?)?;
        let mut data=old[..old.len().min(size)].to_vec();
        data.resize(size,0);
        let array=self.allocate("[B",Data::Bytes(data))?;
        self.put(buffer.storage,"array",array)?;
        buffer.writer=buffer.writer.min(size);
        buffer.reader=buffer.reader.min(size);
        Ok(())
    }

    fn ensure_space(&mut self,buffer:&mut Buffer,n:usize)->Result<()>{
        if buffer.read_only{return Err(Fault::new("java/nio/ReadOnlyBufferException","read-only buffer"));}
        let end=buffer.writer.checked_add(n).ok_or_else(bounds)?;
        if end>self.capacity(*buffer)?{
            if end>buffer.maximum.min(LIMIT){return Err(bounds());}
            let size=end.next_power_of_two().max(64).min(buffer.maximum);
            self.buffer_capacity(buffer,size)?;
        }
        Ok(())
    }

    fn adjust_references(&mut self,buffer:Buffer,amount:i32,retaining:bool)->Result<bool>{
        if buffer.immortal{return Ok(false);}
        let released=self.change_count(buffer.storage,amount,retaining)?;
        if released{
            self.put(buffer.storage,"array",Value::Null)?;
            let components=self.field(buffer.storage,"components");
            if components!=Value::Null{
                for component in std::mem::take(self.vm.heap.values_mut(components)?){self.release_packet(component)?;}
            }
        }
        Ok(released)
    }

    fn change_count(&mut self,storage:Value,amount:i32,retaining:bool)->Result<bool>{
        let old=self.field(storage,"refCnt").int()?;
        if amount<=0||old<=0{return Err(released());}
        let next=if retaining{old.checked_add(amount)}else{old.checked_sub(amount).filter(|&n|n>=0)}.ok_or_else(released)?;
        self.put(storage,"refCnt",Value::Int(next))?;
        Ok(next==0)
    }

    fn buffer_view(&mut self,source:&mut Buffer,name:&str,args:&[Value])->Result<Value>{
        let mut view=*source;
        if name.ends_with("Slice")||name=="slice"{
            let (start,n)=match args{
                []=>(source.reader,source.readable()),
                [n]=>(source.reader,index(*n)?),
                [start,n]=>(index(*start)?,index(*n)?),
                _=>return Err(bounds())
            };
            let sequential=name.starts_with("read");
            let cap=if sequential{source.writer}else{self.capacity(*source)?};
            let range=source.range(start,n,cap)?;
            view=Buffer{offset:range.start,limit:Some(n),maximum:n,reader:0,writer:n,reader_mark:0,writer_mark:0,..view};
            if sequential{source.reader+=n;}
        }
        view.read_only|=name=="asReadOnly";
        if name.to_ascii_lowercase().contains("retain"){self.adjust_references(view,1,true)?;}
        self.allocate(BUF,Data::Buffer(Box::new(view)))
    }

    pub(super) fn buffer_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        match (m.class,m.name){
            (POOL|UNPOOLED_ALLOC|ALLOC,"DEFAULT")=>self.named(if m.class==ALLOC{POOL}else{m.class},"DEFAULT").map(Some),
            (UNPOOLED,"EMPTY_BUFFER")=>{
                let array=self.allocate("[B",Data::Bytes(Vec::new()))?;
                let value=self.wrap_array(array,0,0)?;
                let (_,mut buffer)=self.buffer_handle(value)?;
                buffer.immortal=true;
                self.buffer_indices(value,buffer)?;
                Ok(Some(value))
            }
            _=>Ok(None)
        }
    }

    fn make_buffer(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "compositeBuffer"|"compositeDirectBuffer"|"compositeHeapBuffer"=>{
                let max=args.first().map_or(Ok(16),|&value|index(value))?;
                if max==0{return Err(bounds());}
                let storage=self.new_object(COUNTED)?;
                let array=self.allocate("[B",Data::Bytes(Vec::new()))?;
                let components=self.list(Vec::new())?;
                self.put(storage,"components",components)?;
                self.put(storage,"array",array)?;
                self.put(storage,"refCnt",Value::Int(1))?;
                self.put(storage,"maxComponents",Value::Int(max as i32))?;
                let buffer=Buffer{storage,direct:m.name=="compositeDirectBuffer",maximum:i32::MAX as usize,..Default::default()};
                self.allocate(COMPOSITE,Data::Buffer(Box::new(buffer)))?
            }
            "buffer"|"heapBuffer"|"ioBuffer"|"directBuffer"=>{
                let initial=args.first().map_or(Ok(256),|&v|index(v))?;
                let max=args.get(1).map_or(Ok(i32::MAX as usize),|&v|index(v))?;
                if initial>max||initial>LIMIT{return Err(bounds());}
                let array=self.allocate("[B",Data::Bytes(vec![0;initial]))?;
                let value=self.wrap_array(array,0,max)?;
                if let Data::Buffer(buffer)=&mut self.object_mut(value)?.data{buffer.direct=matches!(m.name,"directBuffer"|"ioBuffer");}
                value
            }
            "wrappedBuffer"|"copiedBuffer"|"unreleasableBuffer"|"unmodifiableBuffer"=>{
                let first=arg(args,0)?;
                if self.vm.heap.class(first)?=="[B"{
                    let len=self.bytes(first)?.len();
                    if m.name=="wrappedBuffer"{
                        let value=self.wrap_array(first,len,len)?;
                        if args.len()==1{value}else{
                            let (_,mut buffer)=self.buffer_handle(value)?;
                            self.buffer_view(&mut buffer,"slice",&args[1..])?
                        }
                    }else{
                        let start=args.get(1).map_or(Ok(0),|&n|index(n))?;
                        let count=args.get(2).map_or(Ok(len),|&n|index(n))?;
                        let bytes=self.bytes(first)?.get(start..start.saturating_add(count)).ok_or_else(bounds)?;
                        self.byte_buf(bytes.to_vec())?
                    }
                }else if self.vm.heap.class(first)?=="java/lang/String"{
                    self.byte_buf(charset::encode(self.text(first)?,self.text(arg(args,1)?)?)?)?
                }else{
                    let (_,mut buffer)=self.buffer_handle(first)?;
                    if m.name=="copiedBuffer"{
                        let bytes=self.buffer_region(buffer,buffer.reader,buffer.readable())?.to_vec();
                        self.byte_buf(bytes)?
                    }else{
                        buffer.immortal|=m.name=="unreleasableBuffer";
                        buffer.read_only|=m.name=="unmodifiableBuffer";
                        self.allocate(BUF,Data::Buffer(Box::new(buffer)))?
                    }
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
