use super::{ARRAY,OBJECT,NULL,PRIMITIVE,ELEMENT,TOKEN};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const WRITER:&str="com/google/gson/stream/JsonWriter";
pub(in crate::java) const ADAPTER:&str="com/google/gson/TypeAdapter";
pub(super) const CONTEXT:&str="com/google/gson/JsonSerializationContext";

fn state(message:&str)->Fault{
    Fault::new("java/lang/IllegalStateException",message)
}

impl Execution<'_>{
    pub(in crate::java) fn create_gson_adapter(&mut self,factory:Value,gson:Value,token:Value)->Result<Value>{
        self.virtual_call(factory,"create",
            "(Lcom/google/gson/Gson;Lcom/google/gson/reflect/TypeToken;)Lcom/google/gson/TypeAdapter;",&[gson,token])
    }

    pub(super) fn gson_adapter(&mut self,gson:Value,ty:Value)->Result<Value>{
        use Value::Null;
        let (raw,token)=if self.vm.heap.class(ty)?==TOKEN{(self.field(ty,"type"),ty)}else{
            let token=self.new_object(TOKEN)?;
            (ty,self.token_type(token,ty)?)
        };
        let name=self.text(raw)?.to_owned();
        let key=format!("adapter:{name}");
        let value=self.field(gson,&key);
        if value!=Null{return Ok(value);}
        let raw=self.raw_type(raw)?;
        let raw_name=self.text(raw)?.to_owned();
        let hierarchy=self.field(gson,"hierarchy");
        if hierarchy!=Null{
            for &(target,adapter) in self.pairs(hierarchy)?.to_vec().iter().rev(){
                let class=self.text(target)?.to_owned();
                if self.vm.classes.is_a(self.owner,&raw_name,&class)?{return Ok(adapter);}
            }
        }
        let factories=self.field(gson,"factories");
        for factory in self.vm.heap.values(factories).unwrap_or_default().to_vec(){
            let adapter=self.create_gson_adapter(factory,gson,token)?;
            if adapter!=Null{
                self.put(gson,&key,adapter)?;
                return Ok(adapter);
            }
        }
        Ok(Null)
    }

    fn adapter_tree(&mut self,gson:Value,adapter:Value,value:Value,ty:Value)->Result<Value>{
        if self.is_instance(adapter,"com/google/gson/JsonSerializer")?{
            let context=self.new_object(CONTEXT)?;
            self.put(context,"gson",gson)?;
            return self.virtual_call(adapter,"serialize","(Ljava/lang/Object;Ljava/lang/reflect/Type;Lcom/google/gson/JsonSerializationContext;)Lcom/google/gson/JsonElement;",&[value,ty,context]);
        }
        let writer=self.allocate(WRITER,Data::Values(Vec::new()))?;
        self.put(writer,"serializeNulls",self.field(gson,"serializeNulls"))?;
        self.virtual_call(adapter,"write","(Lcom/google/gson/stream/JsonWriter;Ljava/lang/Object;)V",&[writer,value])?;
        if !self.vm.heap.values(writer)?.is_empty(){return Err(state("incomplete JSON document"));}
        let root=self.field(writer,"root");
        if root==Value::Null{return Err(state("missing JSON document"));}
        Ok(root)
    }

    fn gson_map(&mut self,gson:Value,value:Value,ty:Value,depth:usize)->Result<Value>{
        let complex=self.field(gson,"enableComplexMapKeySerialization").truth();
        let types=if self.vm.heap.class(ty)?==crate::java::types::GENERIC{self.generic_arguments(ty)?}else{Vec::new()};
        let key_type=types.first().copied().unwrap_or_default();
        let value_type=types.get(1).copied().unwrap_or_default();
        let mut entries=Vec::new();
        let mut as_array=false;
        for (key,item) in self.pairs(value)?.to_vec(){
            let key=if complex{
                let key=self.gson_tree(gson,key,key_type,depth+1)?;
                as_array|=matches!(self.vm.heap.class(key)?,ARRAY|OBJECT);
                key
            }else{
                let key=self.describe(key,"")?;
                self.string(key)?
            };
            let item=self.gson_tree(gson,item,value_type,depth+1)?;
            entries.push((key,item));
        }
        if as_array{
            let pairs=entries.into_iter().map(|(k,v)|self.allocate(ARRAY,Data::Values(vec![k,v]))).collect::<Result<_>>()?;
            self.allocate(ARRAY,Data::Values(pairs))
        }else{
            let serialize_nulls=self.field(gson,"serializeNulls").truth();
            let mut pairs=Vec::new();
            for (key,item) in entries{
                if !serialize_nulls&&self.vm.heap.class(item)?==NULL{continue;}
                let key=if complex{
                    let key=match self.encode_data(key)?{
                        serde_json::Value::String(text)=>text,
                        other=>other.to_string()
                    };
                    self.string(key)?
                }else{key};
                pairs.push((key,item));
            }
            self.allocate(OBJECT,Data::Map(pairs))
        }
    }

    pub(in crate::java) fn gson_tree(&mut self,gson:Value,value:Value,ty:Value,depth:usize)->Result<Value>{
        use Value::Null;
        if depth>64{return Err(state("JSON nesting exceeds 64"));}
        self.charge(1)?;
        let mut ty=ty;
        if let Value::Ref(_)=value{
            let class=self.vm.heap.class(value)?;
            if super::assignable(class,ELEMENT){return Ok(value);}
            let class=class.to_owned();
            if ty==Null{ty=self.vm.heap.class_object(self.module(value),&class)?;}
            let registered=self.field(gson,&format!("writer:{}",self.text(ty)?));
            let adapter=if registered==Null{self.gson_adapter(gson,ty)?}else{registered};
            if adapter!=Null&&(!self.is_instance(adapter,"com/google/gson/JsonDeserializer")?
                ||self.is_instance(adapter,"com/google/gson/JsonSerializer")?){
                return self.adapter_tree(gson,adapter,value,ty);
            }
        }
        self.gson_default_tree(gson,value,ty,depth)
    }

    pub(super) fn gson_default_tree(&mut self,gson:Value,value:Value,ty:Value,depth:usize)->Result<Value>{
        use Value::Null;
        if value==Null{return self.named(NULL,"null");}
        if let Value::Ref(_)=value{
            let class=self.vm.heap.class(value)?.to_owned();
            if class=="java/util/Date"&&self.field(gson,"dateFormat")!=Null{
                let text=self.format_date(self.field(gson,"dateFormat"),value)?;
                return self.json_element(serde_json::Value::String(self.text(text)?.to_owned()),0);
            }
            if matches!(self.object(value)?.data,Data::Map(_)){return self.gson_map(gson,value,ty,depth);}
            if matches!(self.object(value)?.data,Data::Empty)&&let Some(class)=self.vm.classes.find(self.module(value),&class)?
                &&!class.file.access_flags.contains(ristretto_classfile::ClassAccessFlags::ENUM){
                return self.gson_object(gson,value,class,depth);
            }
            if matches!(self.object(value)?.data,Data::Values(_)|Data::PackedArray(_)){
                let items=self.vm.heap.values(value)?.into_owned();
                let element=if self.vm.heap.class(ty)?=="java/lang/reflect/ParameterizedType"{
                    self.generic_arguments(ty)?.first().copied().unwrap_or_default()
                }else{Null};
                let mut array=Vec::with_capacity(items.len());
                for item in items{array.push(self.gson_tree(gson,item,element,depth+1)?);}
                return self.allocate(ARRAY,Data::Values(array));
            }
        }
        let json=self.encode_data(value)?;
        self.json_element(json,0)
    }

    pub(super) fn writer_add(&mut self,writer:Value,value:Value)->Result<()>{
        use Value::Null;
        let parent=self.vm.heap.values(writer)?.last().copied();
        match parent{
            None=>{
                if self.field(writer,"root")!=Null{return Err(state("multiple JSON roots"));}
                self.put(writer,"root",value)?;
            }
            Some(target) if self.vm.heap.class(target)?==ARRAY=>{
                self.vm.heap.reserve(size_of::<Value>())?;
                self.vm.heap.values_mut(target)?.push(value);
            }
            Some(target)=>{
                let key=self.field(writer,"pending");
                if key==Null{return Err(state("expected a property name"));}
                if self.vm.heap.class(value)?!=NULL||self.field(writer,"serializeNulls").truth(){self.map_put(target,key,value)?;}
                self.put(writer,"pending",Null)?;
            }
        }
        Ok(())
    }

    pub(super) fn json_writer(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        match m.name{
            "<init>"=>{
                self.object_mut(this)?.data=Data::Values(Vec::new());
                self.put(this,"output",first()?)?;
                self.put(this,"serializeNulls",true.into())?;
            }
            "beginObject"|"beginArray"=>{
                if self.vm.heap.values(this)?.len()>=64{return Err(state("JSON nesting exceeds 64"));}
                let container=if m.name=="beginObject"{self.allocate(OBJECT,Data::Map(Vec::new()))?}else{self.allocate(ARRAY,Data::Values(Vec::new()))?};
                self.writer_add(this,container)?;
                self.vm.heap.reserve(size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.push(container);
            }
            "name"=>{
                let top=self.vm.heap.values(this)?.last().copied().unwrap_or_default();
                if self.vm.heap.class(top).ok()!=Some(OBJECT)||self.field(this,"pending")!=Null{return Err(state("unexpected property name"));}
                self.text(first()?)?;
                self.put(this,"pending",first()?)?;
            }
            "value"|"nullValue"|"jsonValue"=>{
                let value=args.first().copied().unwrap_or(Null);
                if !self.field(this,"lenient").truth()&&matches!(value,Value::Double(n) if !n.is_finite()){
                    return Err(Fault::new("java/lang/IllegalArgumentException","non-finite JSON number"));
                }
                let item=if value==Null{self.named(NULL,"null")?}else if m.name=="jsonValue"{
                    let json=self.read_json(value,false)?;
                    self.json_element(json,0)?
                }else{
                    let value=if m.descriptor.starts_with("(Z"){self.boxed("java/lang/Boolean",value)?}else{value};
                    let element=self.new_object(PRIMITIVE)?;
                    self.put(element,"value",value)?;
                    element
                };
                self.writer_add(this,item)?;
            }
            "endObject"|"endArray"=>{
                let expected=if m.name=="endObject"{OBJECT}else{ARRAY};
                let top=self.vm.heap.values_mut(this)?.pop().ok_or_else(||state("unmatched closing delimiter"))?;
                if self.vm.heap.class(top)?!=expected||self.field(this,"pending")!=Null{return Err(state("incomplete JSON object or array"));}
            }
            "setLenient"=>self.put(this,"lenient",first()?)?,
            "isLenient"=>return Ok(Some(self.field(this,"lenient").truth().into())),
            "setIndent"=>{
                if self.text(first()?)?.len()>128{return Err(state("JSON indentation exceeds limit"));}
                self.put(this,"indent",first()?)?;
            }
            "setSerializeNulls"=>self.put(this,"serializeNulls",first()?)?,
            "getSerializeNulls"=>return Ok(Some(self.field(this,"serializeNulls").truth().into())),
            "flush"|"close"=>{
                let output=self.field(this,"output");
                if !self.vm.heap.values(this)?.is_empty(){
                    if m.name=="close"{return Err(state("incomplete JSON document"));}
                }else if output!=Null{
                    let root=self.field(this,"root");
                    if root!=Null&&!self.field(this,"written").truth(){
                        let data=self.encode_data(root)?;
                        let indent=self.text(self.field(this,"indent")).unwrap_or_default();
                        let json=if indent.is_empty(){data.to_string()}else{
                            let mut bytes=Vec::new();
                            let formatter=serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
                            let mut serializer=serde_json::Serializer::with_formatter(&mut bytes,formatter);
                            serde::Serialize::serialize(&data,&mut serializer).map_err(|e|state(&e.to_string()))?;
                            String::from_utf8(bytes).map_err(|e|state(&e.to_string()))?
                        };
                        let text=self.string(json)?;
                        self.virtual_call(output,"write","(Ljava/lang/String;)V",&[text])?;
                        self.put(this,"written",true.into())?;
                    }
                    self.virtual_call(output,m.name,"()V",&[])?;
                }
            }
            _=>return Ok(None)
        }
        Ok(Some(if m.result()=="V"{Null}else{this}))
    }
}
