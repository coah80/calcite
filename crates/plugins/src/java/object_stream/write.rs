use super::{schema::*, *};
use calcite_java_core::mutf8;

impl State{
    pub(super) fn write_block(&mut self,bytes:&[u8]){
        if let Ok(len)=u8::try_from(bytes.len()){
            self.data.extend([BLOCK,len]);
        }else{
            self.data.push(LONG_BLOCK);
            self.data.extend((bytes.len() as u32).to_be_bytes());
        }
        self.data.extend(bytes);
    }

    fn utf(&mut self,text:&str)->Result<()>{
        let mut errors=Vec::new();
        mutf8::write(text,&mut self.data,&mut errors);
        if let Some(error)=errors.first(){return Err(Fault::new("java/io/UTFDataFormatException",error.exception()));}
        Ok(())
    }

    fn write_reference(&mut self,handle:u32){
        self.data.push(REF);
        self.data.extend(handle.to_be_bytes());
    }

    fn write_string(&mut self,text:&str,value:Value)->Result<()>{
        self.handle(value)?;
        let start=self.data.len();
        self.data.push(STRING);
        self.data.extend([0,0]);
        mutf8::write_body(text,&mut self.data);
        let len=self.data.len()-start-3;
        if let Ok(n)=u16::try_from(len){
            self.data[start+1..start+3].copy_from_slice(&n.to_be_bytes());
        }else{
            self.data[start]=LONG_STRING;
            self.data.splice(start+1..start+3,(len as u64).to_be_bytes());
        }
        Ok(())
    }

    fn write_descriptor(&mut self,name:&str)->Result<()>{
        if let Some((&handle,_))=self.descriptors.iter().find(|(_,n)|n.as_str()==name){
            self.write_reference(handle);
            return Ok(());
        }
        let class=layout(name)?;
        self.data.push(CLASS);
        self.utf(name)?;
        self.data.extend(class.uid.to_be_bytes());
        let handle=self.handle(Value::Null)?;
        self.descriptors.insert(handle,name.into());
        self.data.push(class.flags);
        self.data.extend((class.fields.len() as u16).to_be_bytes());
        for &(key,ty) in class.fields{
            self.data.push(ty.as_bytes()[0]);
            self.utf(key)?;
            if scalar(ty).is_none(){self.write_string(ty,Value::Null)?;}
        }
        self.data.push(END);
        if let Some(parent)=class.parent{self.write_descriptor(parent)?;}else{self.data.push(NULL);}
        Ok(())
    }

    fn plugin_descriptor(&mut self,exec:&mut Execution<'_>,class:&Class,parents:&[Arc<Class>],flags:u8)->Result<()>{
        let name=class.name.replace('/',".");
        if let Some((&handle,_))=self.descriptors.iter().find(|(_,n)|n.as_str()==name){
            self.write_reference(handle);
        }else{
            let uid=if serial_uid_declared(class)&&flags!=0x12{exec.static_field(Member::new(&class.name,"serialVersionUID","J"),None)?.long()?}else{0};
            let fields=serial_fields(class)?;
            self.data.push(CLASS);
            self.utf(&name)?;
            self.data.extend(uid.to_be_bytes());
            let handle=self.handle(Value::Null)?;
            self.descriptors.insert(handle,name.into());
            self.data.push(flags);
            self.data.extend((fields.len() as u16).to_be_bytes());
            for (key,ty) in fields{
                self.data.push(ty.as_bytes()[0]);
                self.utf(key)?;
                if scalar(ty).is_none(){self.write_string(ty,Value::Null)?;}
            }
            self.data.push(END);
            if let Some((parent,rest))=parents.split_first(){self.plugin_descriptor(exec,parent,rest,2)?;}
            else if flags==0x12{self.write_descriptor("java.lang.Enum")?;}
            else{self.data.push(NULL);}
        }
        Ok(())
    }

    fn write_custom(&mut self,exec:&mut Execution<'_>,value:Value,class:&Class)->Result<()>{
        self.data.push(OBJECT);
        self.plugin_descriptor(exec,class,&[],3)?;
        self.handle(value)?;
        let target=exec.field(self.stream,"objectTarget");
        exec.stream_write(target,&self.data)?;
        self.data.clear();
        self.call_custom(exec,&class.name,value)?;
        self.data.push(END);
        Ok(())
    }

    fn start(&mut self,name:&str,value:Value)->Result<()>{
        self.data.push(if name.starts_with('['){ARRAY}else{OBJECT});
        self.write_descriptor(name)?;
        self.handle(value)?;
        Ok(())
    }

    fn write_array(&mut self,exec:&mut Execution<'_>,value:Value,name:&str,depth:usize)->Result<()>{
        self.start(name,value)?;
        let n=exec.object(value)?.data.array_len()?;
        self.data.extend((n as u32).to_be_bytes());
        exec.charge(n)?;
        if name=="[B"{self.data.extend(exec.bytes(value)?);}
        else if let Some(kind)=scalar(&name[1..]){
            for i in 0..n{
                let item=exec.object(value)?.data.array_get(i)?;
                self.data.extend(binary::encode_number(kind,item)?);
            }
        }else{
            for i in 0..n{
                let item=exec.object(value)?.data.array_get(i)?;
                self.write_object(exec,item,depth+1)?;
            }
        }
        Ok(())
    }

    fn write_map(&mut self,exec:&mut Execution<'_>,value:Value,depth:usize)->Result<()>{
        self.start(LINKED,value)?;
        let len=exec.pairs(value)?.len();
        let capacity=((len*4/3).max(1).next_power_of_two().max(16)) as u32;
        self.data.extend(0.75f32.to_be_bytes());
        self.data.extend((capacity*3/4).to_be_bytes());
        let mut header=capacity.to_be_bytes().to_vec();
        header.extend((len as u32).to_be_bytes());
        self.write_block(&header);
        for (key,item) in exec.pairs(value)?.to_vec(){
            self.write_object(exec,key,depth+1)?;
            self.write_object(exec,item,depth+1)?;
        }
        self.data.extend([END,0]);
        Ok(())
    }

    pub(super) fn write_object(&mut self,exec:&mut Execution<'_>,value:Value,depth:usize)->Result<()>{
        exec.charge(4)?;
        if depth>64||self.data.len()>MAX_BYTES{return Err(invalid("object graph exceeds limits"));}
        if value==Value::Null{self.data.push(NULL);return Ok(());}
        if let Some(&handle)=self.objects.get(&value.index()?){self.write_reference(handle);return Ok(());}
        let class=exec.object(value)?.class.clone();
        if &*class=="java/lang/String"{return self.write_string(exec.text(value)?,value);}
        let name=class.replace('/',".");
        if name.starts_with('['){return self.write_array(exec,value,&name,depth);}
        if self.bukkit&&let Some(map)=exec.serialize_config(value)?{
            self.start(WRAPPER,value)?;
            return self.write_map(exec,map,depth+1);
        }
        let owner=exec.object(value)?.owner;
        if let Some(custom)=custom_class(exec,owner,&class,"writeObject",WRITE_METHOD)?{
            return self.write_custom(exec,value,&custom);
        }
        match name.as_str(){
            UUID=>{
                self.start(UUID,value)?;
                let id=exec.id(value)?;
                self.data.extend((id as u64).to_be_bytes());
                self.data.extend(((id>>64) as u64).to_be_bytes());
            }
            DATE=>{
                self.start(DATE,value)?;
                self.write_block(&exec.field(value,"millis").long()?.to_be_bytes());
                self.data.push(END);
            }
            _ if matches!(exec.object(value)?.data,Data::Map(_))=>self.write_map(exec,value,depth)?,
            _ if matches!(exec.object(value)?.data,Data::Values(_))=>{
                let set=exec.is_instance(value,"java/util/Set")?;
                self.start(if set{SET}else{LIST},value)?;
                let len=exec.vm.heap.values(value)?.len() as u32;
                let mut fields=Vec::new();
                if set{
                    fields.extend(len.next_power_of_two().max(16).to_be_bytes());
                    fields.extend(0.75f32.to_be_bytes());
                }else{self.data.extend(len.to_be_bytes());}
                fields.extend(len.to_be_bytes());
                self.write_block(&fields);
                for index in 0..len{
                    let item=exec.object(value)?.data.array_get(index as usize)?;
                    self.write_object(exec,item,depth+1)?;
                }
                self.data.push(END);
            }
            _ if layout(&name).is_err()=>{
                let hierarchy=serial_hierarchy(exec,owner,&class)?;
                let Some((head,parents))=hierarchy.split_first() else{return Err(Fault::new("java/io/NotSerializableException",name))};
                let enumeration=head.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM);
                self.data.push(if enumeration{ENUM}else{OBJECT});
                self.plugin_descriptor(exec,head,parents,if enumeration{0x12}else{2})?;
                self.handle(value)?;
                if enumeration{return self.write_object(exec,exec.field(value,"name"),depth+1);}
                for class in hierarchy.iter().rev(){
                    for (key,ty) in serial_fields(class)?{
                        let field=exec.object(value)?.get(&format!("{}.{key}",class.name)).unwrap_or_else(||Value::zero(ty));
                        if let Some(kind)=scalar(ty){self.data.extend(binary::encode_number(kind,field)?);}
                        else{self.write_object(exec,field,depth+1)?;}
                    }
                }
            }
            _=>{
                let kind=layout(&name).ok().and_then(|l|l.fields.first()).and_then(|(field,ty)|(*field=="value").then(||scalar(ty)).flatten())
                    .ok_or_else(||Fault::new("java/io/NotSerializableException",&name))?;
                self.start(&name,value)?;
                self.data.extend(binary::encode_number(kind,exec.field(value,"value"))?);
            }
        }
        Ok(())
    }
}
