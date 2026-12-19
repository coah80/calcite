use super::{schema::*, *};
use calcite_java_core::mutf8;

impl State{
    fn take(&mut self,n:usize)->Result<&[u8]>{
        let end=self.pos.checked_add(n).ok_or_else(eof)?;
        let data=self.data.get(self.pos..end).ok_or_else(eof)?;
        self.pos=end;
        Ok(data)
    }

    fn byte(&mut self)->Result<u8>{Ok(self.take(1)?[0])}

    fn read<const N:usize>(&mut self)->Result<[u8;N]>{
        self.take(N)?.try_into().map_err(|_|eof())
    }

    fn u32(&mut self)->Result<u32>{Ok(u32::from_be_bytes(self.read()?))}

    fn count(&mut self)->Result<usize>{
        let n=self.u32()? as usize;
        if n>MAX_HANDLES||n>self.data.len()-self.pos{return Err(invalid("invalid collection size"));}
        Ok(n)
    }

    fn expect(&mut self,value:u8)->Result<()>{
        if self.byte()?!=value{return Err(invalid("unexpected stream token"));}
        Ok(())
    }

    pub(super) fn block(&mut self)->Result<&[u8]>{
        let n=match self.byte()?{
            BLOCK=>self.byte()? as usize,
            LONG_BLOCK=>self.u32()? as usize,
            _=>return Err(invalid("expected block data"))
        };
        self.take(n)
    }

    fn reference(&mut self)->Result<Value>{
        let index=self.u32()?.checked_sub(BASE).ok_or_else(||invalid("invalid back-reference"))?;
        self.refs.get(index as usize).copied().filter(|v|*v!=Value::Null).ok_or_else(||invalid("missing object handle"))
    }

    fn text(&mut self,long:bool)->Result<String>{
        let n=if long{usize::try_from(u64::from_be_bytes(self.read()?)).map_err(|_|eof())?}else{u16::from_be_bytes(self.read()?) as usize};
        mutf8::decode(self.take(n)?).map(|(s,_)|s).ok_or_else(||invalid("invalid modified UTF-8"))
    }

    fn string(&mut self,exec:&mut Execution<'_>,long:bool)->Result<Value>{
        let text=self.text(long)?;
        exec.charge(text.len())?;
        let value=exec.string(text)?;
        self.handle(value)?;
        Ok(value)
    }

    fn descriptor(&mut self,exec:&mut Execution<'_>,depth:usize)->Result<String>{
        if depth>32{return Err(invalid("invalid serializable class hierarchy"));}
        let tag=self.byte()?;
        if tag==REF{
            let handle=self.u32()?;
            return self.descriptors.get(&handle).cloned().ok_or_else(||invalid("missing class handle"));
        }
        if tag!=CLASS{return Err(invalid("expected class descriptor"));}
        let name=self.text(false)?;
        let class=match layout(&name){
            Ok(class)=>class,
            Err(error)=>return self.custom_descriptor(exec,name,error,depth)
        };
        if i64::from_be_bytes(self.read()?)!=class.uid&&!name.starts_with('['){
            return Err(Fault::new("java/io/InvalidClassException",format!("{name}: incorrect serialVersionUID")));
        }
        let handle=self.handle(Value::Null)?;
        if self.byte()?!=class.flags||u16::from_be_bytes(self.read()?) as usize!=class.fields.len(){
            return Err(invalid("unexpected serialized class layout"));
        }
        for &(key,ty) in class.fields{
            if self.byte()?!=ty.as_bytes()[0]||self.text(false)?!=key{return Err(invalid("unexpected serialized field"));}
            if scalar(ty).is_none(){
                let kind=match self.byte()?{
                    STRING=>self.string(exec,false)?,
                    REF=>self.reference()?,
                    _=>return Err(invalid("expected object field signature"))
                };
                if exec.text(kind)?!=ty{return Err(invalid("unexpected serialized field signature"));}
            }
        }
        self.expect(END)?;
        if let Some(parent)=class.parent{
            if self.descriptor(exec,depth+1)?!=parent{return Err(invalid("incorrect parent descriptor"));}
        }else{self.expect(NULL)?;}
        self.descriptors.insert(handle,name.clone());
        Ok(name)
    }

    fn custom_descriptor(&mut self,exec:&mut Execution<'_>,name:String,error:Fault,depth:usize)->Result<String>{
        let internal=name.replace('.',"/");
        self.admit(&name,None,depth+1)?;
        if custom_class(exec,exec.owner,&internal,"readObject",READ_METHOD)?.is_none(){
            let hierarchy=serial_hierarchy(exec,exec.owner,&internal)?;
            let Some(class)=hierarchy.first()else{return Err(error)};
            let enumeration=class.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM);
            let uid=if enumeration{0}else{exec.static_field(Member::new(&internal,"serialVersionUID","J"),None)?.long()?};
            if i64::from_be_bytes(self.read()?)!=uid{return Err(Fault::new("java/io/InvalidClassException","serialVersionUID mismatch"));}
            let handle=self.handle(Value::Null)?;
            self.expect(if enumeration{0x12}else{2})?;
            let fields=serial_fields(class)?;
            if u16::from_be_bytes(self.read()?) as usize!=fields.len(){return Err(invalid("unexpected field count"));}
            for (key,ty) in fields{
                self.expect(ty.as_bytes()[0])?;
                if self.text(false)?!=key{return Err(invalid("unexpected field name"));}
                if scalar(ty).is_none(){
                    let signature=match self.byte()?{STRING=>self.string(exec,false)?,REF=>self.reference()?,_=>return Err(invalid("expected field signature"))};
                    if exec.text(signature)?!=ty{return Err(invalid("unexpected field signature"));}
                }
            }
            self.expect(END)?;
            let parent=if enumeration{Some("java.lang.Enum".to_owned())}else{hierarchy.get(1).map(|p|p.name.replace('/',"."))};
            if let Some(parent)=parent{
                if self.descriptor(exec,depth+1)?!=parent{return Err(invalid("incorrect parent descriptor"));}
            }else{self.expect(NULL)?;}
            self.descriptors.insert(handle,name.clone());
            return Ok(name);
        }
        self.take(8)?;
        let handle=self.handle(Value::Null)?;
        if self.byte()?&2==0{return Err(Fault::new("java/io/InvalidClassException",format!("{name}: not serializable")));}
        for _ in 0..u16::from_be_bytes(self.read()?){
            let ty=self.byte()?;
            self.text(false)?;
            if matches!(ty,b'L'|b'['){
                match self.byte()?{
                    STRING=>{self.string(exec,false)?;}
                    REF=>{self.reference()?;}
                    _=>return Err(invalid("expected object field signature"))
                }
            }
        }
        self.expect(END)?;
        self.expect(NULL)?;
        self.descriptors.insert(handle,name.clone());
        Ok(name)
    }

    fn read_custom(&mut self,exec:&mut Execution<'_>,name:&str,reference:usize)->Result<Value>{
        let class=name.replace('.',"/");
        let value=exec.new_object(&class)?;
        self.refs[reference]=value;
        exec.put(self.stream,"objectBlock",Value::Null)?;
        self.call_custom(exec,&class,value)?;
        exec.put(self.stream,"objectBlock",Value::Null)?;
        while matches!(self.data.get(self.pos),Some(&BLOCK|&LONG_BLOCK)){self.block()?;}
        self.expect(END)?;
        Ok(value)
    }

    fn read_scalar(&mut self,kind:&str)->Result<Value>{
        let n=binary::width(kind).ok_or_else(||invalid("invalid primitive type"))?;
        binary::decode_number(kind,self.take(n)?)
    }

    fn read_array(&mut self,exec:&mut Execution<'_>,name:&str,depth:usize)->Result<Value>{
        let Some(component)=name.strip_prefix('[')else{return Err(invalid("expected array class"));};
        let len=self.u32()? as usize;
        self.admit(name,Some(len),depth+1)?;
        if len>self.data.len()-self.pos{return Err(eof());}
        exec.charge(len)?;
        if component=="B"{
            let data=self.take(len)?.to_owned();
            let array=exec.allocate("[B",Data::Bytes(data))?;
            self.handle(array)?;
            return Ok(array);
        }
        let class=name.replace('.',"/");
        let array=exec.array(&class,&[Value::Int(len as i32)])?;
        self.handle(array)?;
        let kind=scalar(component);
        for i in 0..len{
            let item=if let Some(kind)=kind{self.read_scalar(kind)?}else{
                let value=self.read_object(exec,depth+1)?;
                let ty=class[1..].strip_prefix('L').and_then(|s|s.strip_suffix(';')).unwrap_or(&class[1..]);
                if value!=Value::Null&&!exec.is_instance(value,ty)?{return Err(invalid("wrong element type"));}
                value
            };
            exec.object_mut(array)?.data.array_set(i,item)?;
        }
        Ok(array)
    }

    fn count_block(&mut self,size:usize)->Result<usize>{
        let data=self.block()?;
        if data.len()!=size{return Err(invalid("unexpected size block length"));}
        let count=u32::from_be_bytes(data[size-4..].try_into().map_err(|_|eof())?) as usize;
        if count>MAX_HANDLES||count>self.data.len()-self.pos{return Err(invalid("invalid object count"));}
        Ok(count)
    }

    fn resolve(&mut self,exec:&mut Execution<'_>,name:&str,depth:usize)->Result<Value>{
        let reference=(self.handle(Value::Null)?-BASE) as usize;
        let value=match name{
            WRAPPER if self.bukkit=>{
                let map=self.read_object(exec,depth+1)?;
                exec.deserialize_config(map,None)?
            }
            IMMUTABLE_MAP=>{
                let keys=self.read_object(exec,depth+1)?;
                let values=self.read_object(exec,depth+1)?;
                let keys=exec.vm.heap.values(keys)?;
                let values=exec.vm.heap.values(values)?;
                if keys.len()!=values.len(){return Err(invalid("map has inconsistent keys and values"));}
                let items=keys.iter().copied().zip(values.iter().copied()).collect();
                exec.allocate("java/util/LinkedHashMap",Data::Map(items))?
            }
            ARRAY_LIST|IMMUTABLE_LIST=>{
                let values=self.read_object(exec,depth+1)?;
                exec.list(exec.vm.heap.values(values)?.to_vec())?
            }
            MAP|LINKED=>{
                self.take(8)?;
                let n=self.count_block(8)?;
                let map=exec.allocate(&name.replace('.',"/"),Data::Map(Vec::new()))?;
                self.refs[reference]=map;
                exec.vm.heap.reserve(n*size_of::<(Value,Value)>())?;
                let mut pairs=Vec::with_capacity(n);
                for _ in 0..n{
                    let key=self.read_object(exec,depth+1)?;
                    let item=self.read_object(exec,depth+1)?;
                    pairs.push((key,item));
                }
                self.expect(END)?;
                if name==LINKED{self.byte()?;}
                exec.object_mut(map)?.data=Data::Map(pairs);
                map
            }
            SET|LIST=>{
                let n=if name==SET{self.count_block(12)?}else{
                    let n=self.count()?;
                    let count=self.count_block(4)?;
                    if n!=count{return Err(invalid("inconsistent list length"));}
                    n
                };
                let items=exec.allocate(&name.replace('.',"/"),Data::Values(Vec::new()))?;
                self.refs[reference]=items;
                exec.vm.heap.reserve(n*size_of::<Value>())?;
                let mut values=Vec::with_capacity(n);
                for _ in 0..n{values.push(self.read_object(exec,depth+1)?);}
                self.expect(END)?;
                exec.object_mut(items)?.data=Data::Values(values);
                items
            }
            UUID=>{
                let lo=u64::from_be_bytes(self.read()?);
                let hi=u64::from_be_bytes(self.read()?);
                exec.uuid(u128::from(hi)<<64|u128::from(lo))?
            }
            DATE=>{
                let millis=i64::from_be_bytes(self.block()?.try_into().map_err(|_|invalid("invalid Date block"))?);
                self.expect(END)?;
                exec.date_value("java/util/Date",millis)?
            }
            _ if layout(name).is_err()=>{
                let internal=name.replace('.',"/");
                let hierarchy=serial_hierarchy(exec,exec.owner,&internal)?;
                if hierarchy.is_empty(){return self.read_custom(exec,name,reference);}
                if hierarchy[0].file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM){return Err(invalid("unexpected enum descriptor"));}
                let object=exec.new_object(&internal)?;
                self.refs[reference]=object;
                for class in hierarchy.iter().rev(){
                    for (key,ty) in serial_fields(class)?{
                        let value=if let Some(kind)=scalar(ty){self.read_scalar(kind)?}else{
                            let value=self.read_object(exec,depth+1)?;
                            let expected=crate::vm::reference_type(ty).unwrap_or(ty);
                            if value!=Value::Null&&!exec.is_instance(value,expected)?{return Err(invalid("incorrect field type"));}
                            value
                        };
                        exec.put(object,&format!("{}.{key}",class.name),value)?;
                    }
                }
                object
            }
            _=>{
                let kind=layout(name)?.fields.first().and_then(|(field,ty)|(*field=="value").then(||scalar(ty)).flatten())
                    .ok_or_else(||invalid("not a serialized scalar"))?;
                exec.boxed(&name.replace('.',"/"),self.read_scalar(kind)?)?
            }
        };
        self.refs[reference]=value;
        Ok(value)
    }

    pub(super) fn read_object(&mut self,exec:&mut Execution<'_>,depth:usize)->Result<Value>{
        if depth>64{return Err(invalid("object nesting exceeds 64"));}
        loop{
            exec.charge(4)?;
            return match self.byte()?{
                RESET if depth==0=>{self.reset();continue;}
                NULL=>Ok(Value::Null),
                REF=>self.reference(),
                STRING=>self.string(exec,false),
                LONG_STRING=>self.string(exec,true),
                ENUM=>{
                    let class=self.descriptor(exec,0)?;
                    self.admit(&class,None,depth+1)?;
                    let internal=class.replace('.',"/");
                    let info=exec.vm.classes.required(exec.owner,&internal)?;
                    if !info.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM){return Err(invalid("expected enum class"));}
                    let reference=(self.handle(Value::Null)?-BASE) as usize;
                    let name=match self.byte()?{STRING=>self.string(exec,false)?,REF=>self.reference()?,_=>return Err(invalid("expected enum name"))};
                    let name=exec.text(name)?.to_owned();
                    if !info.file.fields.iter().any(|field|field.access_flags.contains(ristretto_classfile::FieldAccessFlags::ENUM)&&info.utf8(field.name_index).ok()==Some(&name)){return Err(invalid("unknown enum constant"));}
                    let value=exec.static_field(Member::new(&internal,&name,&format!("L{internal};")),None)?;
                    self.refs[reference]=value;
                    Ok(value)
                }
                OBJECT=>{
                    let class=self.descriptor(exec,0)?;
                    self.admit(&class,None,depth+1)?;
                    self.resolve(exec,&class,depth)
                }
                ARRAY=>{
                    let class=self.descriptor(exec,0)?;
                    self.read_array(exec,&class,depth)
                }
                BLOCK|LONG_BLOCK=>{
                    self.pos-=1;
                    Err(Fault::new("java/io/OptionalDataException","expected object, found block data"))
                }
                _=>Err(invalid("unsupported object stream token"))
            };
        }
    }
}
