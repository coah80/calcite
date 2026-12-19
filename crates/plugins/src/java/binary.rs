use calcite_java_core::mutf8;

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const BUFFER: &str = "java/nio/ByteBuffer";
const ORDER: &str = "java/nio/ByteOrder";

pub(super) fn element(class:&str)->Option<&'static str>{
    Some(match class{
        BUFFER|super::random_access::MAPPED=>"Byte",
        "java/nio/LongBuffer"=>"Long",
        "java/nio/IntBuffer"=>"Int",
        "java/nio/ShortBuffer"=>"Short",
        "java/nio/CharBuffer"=>"Char",
        "java/nio/FloatBuffer"=>"Float",
        "java/nio/DoubleBuffer"=>"Double",
        _=>return None,
    })
}

pub(super) fn width(kind: &str) -> Option<usize> {
    match kind {
        "" | "Boolean" | "Byte" | "UnsignedByte" => Some(1),
        "Short" | "Char" | "UnsignedShort" => Some(2),
        "Medium"|"UnsignedMedium"=>Some(3),
        "Int" | "UnsignedInt" | "Float" => Some(4),
        "Long" | "Double" => Some(8),
        _ => None,
    }
}

pub(super) fn encode_number_into(kind: &str, value: Value, out: &mut [u8; 8]) -> Result<usize> {
    match kind {
        "" | "Byte" => {
            out[0] = value.int()? as u8;
            Ok(1)
        }
        "Boolean" => {
            out[0] = u8::from(value.truth());
            Ok(1)
        }
        "Short" | "Char" => {
            out[..2].copy_from_slice(&(value.int()? as u16).to_be_bytes());
            Ok(2)
        }
        "Medium" => {
            out[..3].copy_from_slice(&value.int()?.to_be_bytes()[1..]);
            Ok(3)
        }
        "Int" => {
            out[..4].copy_from_slice(&value.int()?.to_be_bytes());
            Ok(4)
        }
        "Long" => {
            out[..8].copy_from_slice(&value.long()?.to_be_bytes());
            Ok(8)
        }
        "Float" => {
            out[..4].copy_from_slice(&value.float()?.to_be_bytes());
            Ok(4)
        }
        "Double" => {
            out[..8].copy_from_slice(&value.double()?.to_be_bytes());
            Ok(8)
        }
        _ => Err(Fault::invalid("expected numeric output type")),
    }
}

pub(super) fn encode_number(kind: &str, value: Value) -> Result<Vec<u8>> {
    let mut out = [0u8; 8];
    let len = encode_number_into(kind, value, &mut out)?;
    Ok(out[..len].to_vec())
}

pub(super) fn decode_number(kind: &str, bytes: &[u8]) -> Result<Value> {
    use Value::{Double, Float, Int, Long};
    Ok(match kind {
        "" | "Byte" => Int(i32::from(bytes[0] as i8)),
        "Boolean" => (bytes[0] != 0).into(),
        "UnsignedByte" => Int(i32::from(bytes[0])),
        "Short" => Int(i32::from(i16::from_be_bytes(bytes.try_into().map_err(|_| eof())?))),
        "Char" | "UnsignedShort" => Int(i32::from(u16::from_be_bytes(bytes.try_into().map_err(|_| eof())?))),
        "Medium"|"UnsignedMedium"=>Int(i32::from_be_bytes([if kind=="Medium"&&bytes[0]&128!=0{255}else{0},bytes[0],bytes[1],bytes[2]])),
        "UnsignedInt"=>Long(i64::from(u32::from_be_bytes(bytes.try_into().map_err(|_|eof())?))),
        "Int" => Int(i32::from_be_bytes(bytes.try_into().map_err(|_| eof())?)),
        "Long" => Long(i64::from_be_bytes(bytes.try_into().map_err(|_| eof())?)),
        "Float" => Float(f32::from_be_bytes(bytes.try_into().map_err(|_| eof())?)),
        "Double" => Double(f64::from_be_bytes(bytes.try_into().map_err(|_| eof())?)),
        _ => return Err(Fault::invalid("expected numeric input type")),
    })
}

fn eof() -> Fault {
    Fault::new("java/io/EOFException", "end of data")
}

fn read_only()->Fault{Fault::new("java/nio/ReadOnlyBufferException","read-only buffer")}

pub(super) fn bounds() -> Fault {
    Fault::new("java/lang/IndexOutOfBoundsException", "buffer range")
}

impl Execution<'_> {
    pub(super) fn write_slice(&mut self, array: Value, start: usize, bytes: &[u8]) -> Result<()> {
        let Data::Bytes(out) = &mut self.object_mut(array)?.data else { return Err(bounds()) };
        out.get_mut(start..start.saturating_add(bytes.len())).ok_or_else(bounds)?.copy_from_slice(bytes);
        Ok(())
    }

    pub(super) fn data_stream(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if let Some(kind) = m.name.strip_prefix("write") {
            let bytes = match kind {
                "UTF" => {
                    let mut out = Vec::new();
                    let mut errors = Vec::new();
                    mutf8::write(self.text(first()?)?, &mut out, &mut errors);
                    if let Some(err) = errors.first() {
                        return Err(Fault::new("java/io/UTFDataFormatException", err.exception()));
                    }
                    out
                }
                "Bytes" => self.text(first()?)?.encode_utf16().map(|unit| unit as u8).collect(),
                "Chars" => self.text(first()?)?.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                _ if width(kind).is_some() => encode_number(kind, first()?)?,
                _ => return Ok(None),
            };
            self.stream_write(this, &bytes)?;
            return Ok(Some(Null));
        }
        if m.name == "size" {
            return Ok(Some(Int(self.bytes(self.field(this, "destination"))?.len() as i32)));
        }
        let Some(kind) = m.name.strip_prefix("read") else { return Ok(None) };
        if kind=="UTF"&&this==Null{
            let input=first()?;
            let size=self.virtual_call(input,"readUnsignedShort","()I",&[])?.int()?;
            if !(0..=65535).contains(&size){return Err(bounds());}
            let array=self.array("[B",&[Int(size)])?;
            self.virtual_call(input,"readFully","([B)V",&[array])?;
            let (text,_)=mutf8::decode(self.bytes(array)?).ok_or_else(||Fault::new("java/io/UTFDataFormatException","malformed input"))?;
            return self.string(text).map(Some);
        }
        let stream = if this == Null { first()? } else { this };
        let start = self.field(stream, "cursor").int().unwrap_or_default() as usize;
        let bytes = self.unread_slice(stream,start)?;
        let (n, result) = match kind {
            "UTF" => {
                let mut input=bytes;
                let text=mutf8::read_prefixed(&mut input).map_err(|err|match err.kind(){
                    std::io::ErrorKind::UnexpectedEof=>eof(),
                    _=>Fault::new("java/io/UTFDataFormatException","malformed input")
                })?;
                (bytes.len()-input.len(), self.string(text)?)
            }
            "Fully" => {
                let array = first()?;
                let offset = args.get(1).map_or(Ok(0), |v| v.int())? as usize;
                let count = args.get(2).map_or(Ok(self.bytes(array)?.len() as i32), |v| v.int())? as usize;
                let bytes = bytes.get(..count).ok_or_else(eof)?.to_vec();
                self.write_slice(array, offset, &bytes)?;
                (count, Null)
            }
            _ => {
                let Some(n) = width(kind) else { return Ok(None) };
                (n, decode_number(kind, bytes.get(..n).ok_or_else(eof)?)?)
            }
        };
        self.advance_stream(stream,start,n)?;
        Ok(Some(result))
    }

    pub(super) fn buffer_view_handle(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if matches!(m.name,"byteBufferViewVarHandle"|"byteArrayViewVarHandle"){
            let kind=match self.text(arg(args,0)?)?{
                "[I"=>"Int","[J"=>"Long","[S"=>"Short","[C"=>"Char","[F"=>"Float","[D"=>"Double",
                _=>return Err(Fault::new("java/lang/IllegalArgumentException","expected numeric array view")),
            };
            let little=self.text(arg(args,1)?)?=="LITTLE_ENDIAN";
            let handle=self.allocate("java/lang/invoke/VarHandle",Data::Text(kind.into()))?;
            self.put(handle,"little",little.into())?;
            self.put(handle,"buffer",(m.name=="byteBufferViewVarHandle").into())?;
            return Ok(Some(handle));
        }
        let kind=self.text(this)?.to_owned();
        let Some(n)=width(&kind)else{return Ok(None)};
        let source=arg(args,0)?;
        let (array,limit)=if self.field(this,"buffer").truth(){
            (self.field(source,"array"),self.field(source,"limit").int()? as usize)
        }else{(source,self.bytes(source)?.len())};
        let little=self.field(this,"little").truth();
        let offset=self.field(source,"offset").int().unwrap_or_default() as usize;
        let start=arg(args,1)?.int()? as usize;
        let end=start.checked_add(n).filter(|&v|v<=limit).ok_or_else(bounds)?;
        let start=start.checked_add(offset).ok_or_else(bounds)?;
        let end=end.checked_add(offset).ok_or_else(bounds)?;
        let value=match m.name{
            "get"|"getVolatile"|"getAcquire"|"getOpaque"=>{
                let mut raw=self.bytes(array)?.get(start..end).ok_or_else(bounds)?.to_vec();
                if little{raw.reverse();}
                decode_number(&kind,&raw)?
            }
            "set"|"setVolatile"|"setRelease"|"setOpaque"=>{
                if self.field(source,"readonly").truth(){return Err(read_only());}
                let mut raw=encode_number(&kind,arg(args,2)?)?;
                if little{raw.reverse();}
                self.write_slice(array,start,&raw)?;
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn buffer_segment(&self,buffer:Value)->Result<&[u8]>{
        let kind=element(self.vm.heap.class(buffer)?).ok_or_else(bounds)?;
        let width=width(kind).ok_or_else(bounds)?;
        let pos=self.field(buffer,"position").int()? as usize;
        let limit=self.field(buffer,"limit").int()? as usize;
        let offset=self.field(buffer,"offset").int().unwrap_or_default() as usize;
        let start=pos.checked_mul(width).and_then(|n|offset.checked_add(n)).ok_or_else(bounds)?;
        let end=limit.checked_mul(width).and_then(|n|offset.checked_add(n)).ok_or_else(bounds)?;
        self.bytes(self.field(buffer,"array"))?.get(start..end).ok_or_else(bounds)
    }

    pub(super) fn new_buffer(&mut self,class:&str,array:Value,position:i32,limit:i32,capacity:i32)->Result<Value>{
        if position<0||limit<position||limit>capacity{return Err(bounds());}
        let buffer=self.new_object(class)?;
        self.put(buffer,"array",array)?;
        self.put(buffer,"position",Value::Int(position))?;
        self.put(buffer,"limit",Value::Int(limit))?;
        self.put(buffer,"capacity",Value::Int(capacity))?;
        Ok(buffer)
    }

    pub(super) fn utf16_buffer(&mut self,text:&str,start:i32,end:Option<i32>)->Result<Value>{
        let bytes=super::charset::encode(text,"UTF-16BE")?;
        let n=(bytes.len()/2) as i32;
        self.charge(n as usize)?;
        let data=self.allocate("[B",Data::Bytes(bytes))?;
        self.new_buffer("java/nio/CharBuffer",data,start,end.unwrap_or(n),n)
    }

    pub(super) fn character_buffer(&self,buffer:Value)->Result<String>{
        let array=self.field(buffer,"array");
        if self.vm.heap.class(array)?=="[C"{
            let base=self.field(buffer,"offset").int().unwrap_or_default()/2;
            let pos=self.field(buffer,"position").int()?;
            let limit=self.field(buffer,"limit").int()?;
            let values=self.vm.heap.values(array)?;
            let chars=values.get((base+pos) as usize..(base+limit) as usize).ok_or_else(bounds)?;
            return Ok(char::decode_utf16(chars.iter().map(|v|v.int().unwrap_or_default() as u16))
                .map(|c|c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect());
        }
        let little=self.field(buffer,"little").truth();
        let bytes=self.buffer_segment(buffer)?;
        let words=bytes.chunks_exact(2).map(|v|if little{u16::from_le_bytes([v[0],v[1]])}else{u16::from_be_bytes([v[0],v[1]])});
        Ok(char::decode_utf16(words).map(|c|c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
    }

    pub(super) fn byte_buffer(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if m.class == ORDER {
            if m.name != "nativeOrder" { return Ok(None); }
            return self.named(ORDER, if cfg!(target_endian = "little") { "LITTLE_ENDIAN" } else { "BIG_ENDIAN" }).map(Some);
        }
        if m.class=="java/nio/CharBuffer"&&m.name=="wrap"&&m.descriptor.starts_with("(Ljava/lang/CharSequence;"){
            if first()?==Null{return Err(Fault::null());}
            let text=self.describe(first()?,"")?;
            let start=args.get(1).map_or(Ok(0),|v|v.int())?;
            let end=args.get(2).map(|v|v.int()).transpose()?;
            let view=self.utf16_buffer(&text,start,end)?;
            self.put(view,"readonly",true.into())?;
            return Ok(Some(view));
        }
        if m.class=="java/nio/CharBuffer"&&m.name=="wrap"&&m.descriptor.starts_with("([C"){
            let array=first()?;
            let n=self.object(array)?.data.array_len()? as i32;
            let start=args.get(1).map_or(Ok(0),|v|v.int())?;
            let count=args.get(2).map_or(Ok(n),|v|v.int())?;
            let view=self.new_buffer(m.class,array,start,start.checked_add(count).ok_or_else(bounds)?,n)?;
            self.put(view,"little",cfg!(target_endian="little").into())?;
            return Ok(Some(view));
        }
        if m.class!=BUFFER&&m.name=="allocate"&&let Some(element)=element(m.class){
            let unit=width(element).ok_or_else(bounds)?;
            let n=first()?.int()? as usize;
            if n> (16<<20)/unit{return Err(Fault::new("java/lang/IllegalArgumentException","capacity"));}
            let bytes=if element=="Char"{self.array("[C",&[Int(n as i32)])?}
                else{self.allocate("[B",Data::Bytes(vec![0;n*unit]))?};
            let view=self.new_buffer(m.class,bytes,0,n as i32,n as i32)?;
            self.put(view,"little",cfg!(target_endian="little").into())?;
            return Ok(Some(view));
        }
        if m.class==BUFFER&&matches!(m.name, "wrap" | "allocate" | "allocateDirect") {
            let array = if m.name == "wrap" { first()? } else {
                let len = first()?.int()?;
                if !(0..=16 << 20).contains(&len) { return Err(Fault::new("java/lang/IllegalArgumentException", "capacity")); }
                self.allocate("[B", Data::Bytes(vec![0; len as usize]))?
            };
            let n = self.bytes(array)?.len() as i32;
            let pos = args.get(1).map_or(Ok(0), |v| v.int())?;
            let limit = pos.checked_add(args.get(2).map_or(Ok(n), |v| v.int())?).ok_or_else(bounds)?;
            let buffer=self.new_buffer(BUFFER,array,pos,limit,n)?;
            self.put(buffer, "direct", (m.name == "allocateDirect").into())?;
            return Ok(Some(buffer));
        }
        let array = self.field(this, "array");
        if array == Null { return Ok(None); }
        let pos = self.field(this, "position").int()?;
        let limit = self.field(this, "limit").int()?;
        let class=self.vm.heap.class(this)?.to_owned();
        let Some(element)=element(&class) else{return Ok(None)};
        let unit=width(element).ok_or_else(bounds)?;
        let base=self.field(this,"offset").int().unwrap_or_default() as usize;
        let chars=element=="Char"&&self.vm.heap.class(array)?=="[C";
        let capacity=match self.field(this,"capacity"){Int(n)=>n,_=>self.bytes(array)?.len() as i32};
        let readonly=self.field(this,"readonly").truth();
        let direct = self.field(this, "direct").truth();
        let little = self.field(this, "little").truth();
        let result = match m.name {
            "capacity" => Int(capacity),
            "array" | "arrayOffset" if direct || class!=BUFFER&&!chars => return Err(Fault::new("java/lang/UnsupportedOperationException", "no backing array")),
            "array"|"arrayOffset" if readonly=>return Err(read_only()),
            "array" => array,
            "arrayOffset" => Int((base/unit) as i32),
            "hasArray" => (!direct&&!readonly&&(class==BUFFER||chars)).into(),
            "isDirect" => direct.into(),
            "isReadOnly" => readonly.into(),
            "duplicate"|"asReadOnlyBuffer"|"slice"|"asLongBuffer"|"asShortBuffer"|"asIntBuffer"|"asCharBuffer"|"asFloatBuffer"|"asDoubleBuffer"=>{
                let element_view=m.name.starts_with("as")&&m.name!="asReadOnlyBuffer";
                let new_class=if element_view{crate::vm::reference_type(m.result()).ok_or_else(bounds)?}else{&class};
                let view=self.copy_object(this,new_class)?;
                if m.name=="asReadOnlyBuffer"{self.put(view,"readonly",true.into())?;}
                if element_view||m.name=="slice"{
                    let start=args.first().map_or(Ok(pos),|n|n.int())?;
                    let count=args.get(1).map_or(Ok(limit-pos),|n|n.int())?;
                    if start<0||count<0||start>limit||count>limit-start{return Err(bounds());}
                    let view_unit=width(self::element(new_class).ok_or_else(bounds)?).ok_or_else(bounds)?;
                    let n=(count as usize*unit/view_unit) as i32;
                    self.put(view,"offset",Int((base+start as usize*unit) as i32))?;
                    self.put(view,"position",Int(0))?;
                    self.put(view,"mark",Null)?;
                    self.put(view,"capacity",Int(n))?;
                    self.put(view,"limit",Int(n))?;
                }
                if new_class==BUFFER{self.put(view,"little",false.into())?;}
                view
            }
            "compact"=>{
                if readonly{return Err(read_only());}
                let start=base+pos as usize*unit;
                let end=base+limit as usize*unit;
                if chars{
                    self.array_copy(array,start/2,array,base/2,(end-start)/2)?;
                }else{
                    let Data::Bytes(bytes)=&mut self.object_mut(array)?.data else{return Err(bounds())};
                    if end>bytes.len()||start>end{return Err(bounds());}
                    bytes.copy_within(start..end,base);
                }
                self.put(this,"position",Int(limit-pos))?;
                self.put(this,"limit",Int(capacity))?;
                self.put(this,"mark",Null)?;
                this
            }
            "remaining" | "length" => Int(limit - pos),
            "charAt" if element=="Char"=>{
                let index=pos.checked_add(first()?.int()?).ok_or_else(bounds)?;
                if index<pos||index>=limit{return Err(bounds());}
                self.virtual_call(this,"get","(I)C",&[Int(index)])?
            }
            "hasRemaining" => (limit > pos).into(),
            "position" | "limit" if args.is_empty() => self.field(this, m.name),
            "position" | "limit" => {
                let v = first()?.int()?;
                if v < 0 || v > if m.name == "position" { limit } else { capacity } {
                    return Err(Fault::new("java/lang/IllegalArgumentException", m.name));
                }
                if m.name == "limit" && pos > v { self.put(this, "position", Int(v))?; }
                self.put(this, m.name, Int(v))?;
                if self.field(this, "mark").int().is_ok_and(|n| n > v) { self.put(this, "mark", Null)?; }
                this
            }
            "clear" | "flip" | "rewind" => {
                self.put(this, "position", Int(0))?;
                self.put(this, "mark", Null)?;
                if m.name != "rewind" { self.put(this, "limit", Int(if m.name == "flip" { pos } else { capacity }))?; }
                this
            }
            "mark" => { self.put(this, "mark", Int(pos))?; this }
            "reset" => {
                let mark = self.field(this, "mark");
                if mark == Null { return Err(Fault::new("java/nio/InvalidMarkException", "no mark")); }
                self.put(this, "position", mark)?;
                this
            }
            "order" if args.is_empty() => self.named(ORDER, if little { "LITTLE_ENDIAN" } else { "BIG_ENDIAN" })?,
            "order" => { self.put(this, "little", (self.text(first()?)? == "LITTLE_ENDIAN").into())?; this }
            "append" if element=="Char"&&m.descriptor.starts_with("(C")=>{
                return self.byte_buffer(Member::new(&class,"put","(C)Ljava/nio/CharBuffer;"),this,args);
            }
            "append"|"put" if element=="Char"&&(m.name=="append"||m.descriptor.starts_with("(Ljava/lang/String;"))=>{
                if readonly{return Err(read_only());}
                let source=first()?;
                let text=if m.name=="append"&&source==Null{"null".into()}
                    else if self.vm.heap.class(source)?=="java/lang/String"{std::borrow::Cow::Borrowed(self.text(source)?)}
                    else{std::borrow::Cow::Owned(self.describe(source,"")?)};
                let length=text.encode_utf16().count();
                let start=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
                let end=args.get(2).map_or(Ok(length as i32),|v|v.int())? as usize;
                if start>end||end>length{return Err(bounds());}
                let count=end-start;
                if count>(limit-pos) as usize{return Err(Fault::new("java/nio/BufferOverflowException","put"));}
                let words=text.encode_utf16().skip(start).take(count);
                if chars{
                    let values=words.collect::<Vec<_>>();
                    let data=&mut self.object_mut(array)?.data;
                    for (i,word) in values.into_iter().enumerate(){data.array_set(base/2+pos as usize+i,Int(i32::from(word)))?;}
                }else{
                    let encode=if little{u16::to_le_bytes}else{u16::to_be_bytes};
                    let bytes=words.flat_map(encode).collect::<Vec<_>>();
                    self.write_slice(array,base+pos as usize*unit,&bytes)?;
                }
                self.charge(count/4+1)?;
                self.put(this,"position",Int(pos+count as i32))?;
                this
            }
            "put" if m.descriptor.starts_with("(Ljava/nio/")=>{
                if readonly{return Err(read_only());}
                let src=first()?;
                if src==this{return Err(Fault::new("java/lang/IllegalArgumentException","same buffer"));}
                let start=self.field(src,"position").int()?;
                let count=self.field(src,"limit").int()?-start;
                if count>limit-pos{return Err(Fault::new("java/nio/BufferOverflowException","put"));}
                if element=="Char"{
                    let src_array=self.field(src,"array");
                    if chars&&self.vm.heap.class(src_array)?=="[C"{
                        let from=self.field(src,"offset").int().unwrap_or_default() as usize/2+start as usize;
                        self.array_copy(src_array,from,array,base/2+pos as usize,count as usize)?;
                        self.put(src,"position",Int(start+count))?;
                        self.put(this,"position",Int(pos+count))?;
                        return Ok(Some(this));
                    }
                    let copy=self.array("[C",&[Int(count)])?;
                    self.virtual_call(src,"get","([C)Ljava/nio/CharBuffer;",&[copy])?;
                    return self.byte_buffer(Member::new(&class,"put","([C)Ljava/nio/CharBuffer;"),this,&[copy]);
                }
                let offset=self.field(src,"offset").int().unwrap_or_default() as usize+start as usize*unit;
                let end=offset+count as usize*unit;
                let mut bytes=self.bytes(self.field(src,"array"))?.get(offset..end).ok_or_else(bounds)?.to_vec();
                self.charge(bytes.len()/8+1)?;
                if little!=self.field(src,"little").truth()&&unit>1{for word in bytes.chunks_exact_mut(unit){word.reverse();}}
                self.write_slice(array,base+pos as usize*unit,&bytes)?;
                self.put(src,"position",Int(start+count))?;
                self.put(this,"position",Int(pos+count))?;
                this
            }
            name if name.starts_with("put") || name.starts_with("get") => {
                let writing=name.starts_with("put");
                if writing&&readonly{return Err(read_only());}
                let kind=if name.len()==3{element}else{&name[3..]};
                let Some(bytes_per_value)=width(kind)else{return Ok(None)};
                let bulk=m.descriptor.starts_with("([")||m.descriptor.starts_with("(I[");
                let absolute=if bulk{m.descriptor.starts_with("(I[")}else{args.len()>usize::from(writing)};
                let index=if absolute{first()?.int()?}else{pos};
                let arg_index=usize::from(absolute);
                let (target,offset,count)=if bulk{
                    let data=arg(args,arg_index)?;
                    let len=self.object(data)?.data.array_len()?;
                    let start=args.get(arg_index+1).map_or(Ok(0),|v|v.int())? as usize;
                    let count=args.get(arg_index+2).map_or(Ok(len as i32),|v|v.int())? as usize;
                    if start>len||count>len-start{return Err(bounds());}
                    (data,start,count)
                }else{(Null,0,1)};
                let size=count.checked_mul(bytes_per_value).ok_or_else(bounds)?;
                if index<0||index>limit||size>(limit-index) as usize*unit{
                    if absolute{return Err(bounds());}
                    let error=if writing{"java/nio/BufferOverflowException"}else{"java/nio/BufferUnderflowException"};
                    return Err(Fault::new(error,name));
                }
                if chars{
                    let start=base/2+index as usize;
                    let value=if bulk{
                        let (src,from,dst,to)=if writing{(target,offset,array,start)}else{(array,start,target,offset)};
                        self.array_copy(src,from,dst,to,count)?;
                        this
                    }else if writing{
                        self.object_mut(array)?.data.array_set(start,Int(arg(args,arg_index)?.int()?&0xffff))?;
                        this
                    }else{self.object(array)?.data.array_get(start)?};
                    self.charge(count/4+1)?;
                    if !absolute{self.put(this,"position",Int(index+count as i32))?;}
                    return Ok(Some(value));
                }
                let start=base+index as usize*unit;
                let end=start+size;
                if end>self.bytes(array)?.len(){return Err(bounds());}
                self.charge(size/8+1)?;
                let result=if bulk&&unit==1{
                    let (src,from,dst,to)=if writing{(target,offset,array,start)}else{(array,start,target,offset)};
                    let bytes=self.bytes(src)?.get(from..from+size).ok_or_else(bounds)?.to_vec();
                    self.write_slice(dst,to,&bytes)?;
                    this
                }else if writing{
                    let mut output=Vec::with_capacity(size);
                    for i in 0..count{
                        let value=if bulk{self.vm.heap.values(target)?[offset+i]}else{arg(args,arg_index)?};
                        let mut bytes=encode_number(kind,value)?;
                        if little{bytes.reverse();}
                        output.extend(bytes);
                    }
                    self.write_slice(array,start,&output)?;
                    this
                }else{
                    let mut result=this;
                    for i in 0..count{
                        let pos=start+i*bytes_per_value;
                        let mut bytes=self.bytes(array)?[pos..pos+bytes_per_value].to_vec();
                        if little{bytes.reverse();}
                        let value=decode_number(kind,&bytes)?;
                        if bulk{self.vm.heap.values_mut(target)?[offset+i]=value;}else{result=value;}
                    }
                    result
                };
                if !absolute{self.put(this,"position",Int(index+(size/unit) as i32))?;}
                result
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
