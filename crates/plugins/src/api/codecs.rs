mod patch;
pub(super) mod records;
pub(super) mod saved;

use calcite_nbt::{Compound,Tag,json_to_tag};
use super::inventory::{NMS_STACK,set_tag};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::Item;

pub(crate) const SUCCESS:&str="com/mojang/serialization/DataResult$Success";
pub(crate) const ERROR:&str="com/mojang/serialization/DataResult$Error";
pub(crate) const RESULT:&str="com/mojang/serialization/DataResult";
pub(crate) const VALUE_DECODER:&str="com/mojang/serialization/Decoder";
pub(crate) const VALUE_ENCODER:&str="com/mojang/serialization/Encoder";
pub(crate) const CODEC:&str="com/mojang/serialization/Codec";
const OPS:&str="com/mojang/serialization/DynamicOps";
const JSON_OPS:&str="com/mojang/serialization/JsonOps";
const NBT_OPS:&str="net/minecraft/nbt/NbtOps";
const REPORTER:&str="net/minecraft/util/ProblemReporter";
pub(super) const PATCHED:&str="net/minecraft/core/component/PatchedDataComponentMap";
const DATA_COMPONENTS:&str="net/minecraft/core/component/DataComponents";
const TYPE:&str="net/minecraft/core/component/DataComponentType";
pub(super) const CUSTOM_DATA:&str="net/minecraft/world/item/component/CustomData";
const FIXERS:&str="net/minecraft/util/datafix/DataFixers";
const REFERENCES:&str="net/minecraft/util/datafix/fixes/References";
const FIXER:&str="com/mojang/datafixers/DataFixer";
const REFERENCE:&str="com/mojang/datafixers/DSL$TypeReference";
const DYNAMIC:&str="com/mojang/serialization/Dynamic";
const PAYLOAD_TYPE:&str="net/minecraft/network/protocol/common/custom/CustomPacketPayload$Type";
const PAYLOAD:&str="net/minecraft/network/protocol/common/custom/CustomPacketPayload";
const BUFFERS:&str="net/minecraft/network/codec/ByteBufCodecs";
pub(super) const STREAM:&str="net/minecraft/network/codec/StreamCodec";
const OPERATION:&str="net/minecraft/network/codec/StreamCodec$CodecOperation";
pub(super) const DECODER:&str="net/minecraft/network/codec/StreamDecoder";
pub(super) const ENCODER:&str="net/minecraft/network/codec/StreamEncoder";
pub(super) const SYNCHRONIZER:&str="net/minecraft/server/level/ServerPlayer$1";
const HASH_LOADER:&str="net/minecraft/server/level/ServerPlayer$1$1";
const TYPED:&str="net/minecraft/core/component/TypedDataComponent";
const CUSTOM:&str="minecraft:custom_data";
const PAIR:&str="com/mojang/datafixers/util/Pair";

pub(super) fn native(class:&str)->bool{
    records::native(class)||saved::native(class)||patch::native(class)||matches!(class,PATCHED|"net/minecraft/core/component/DataComponentMap"|TYPED|HASH_LOADER|SUCCESS|ERROR|VALUE_DECODER|VALUE_ENCODER|PAYLOAD|PAYLOAD_TYPE|BUFFERS|STREAM|OPERATION|DECODER|ENCODER|FIXERS|FIXER|DYNAMIC|REFERENCE|CODEC|OPS|RESULT|JSON_OPS|NBT_OPS|CUSTOM_DATA|TYPE|REPORTER|PAIR)
}

impl Execution<'_>{
    pub(super) fn container_synchronizer(&mut self,player:Value)->Result<Value>{
        let existing=self.field(player,"containerSynchronizer");
        if existing!=Value::Null{return Ok(existing);}
        let synchronizer=self.new_object(SYNCHRONIZER)?;
        let loader=self.new_object(HASH_LOADER)?;
        let cache=self.loading_cache(loader,256)?;
        self.put(synchronizer,"cache",cache)?;
        self.put(synchronizer,"this$0",player)?;
        self.put(player,"containerSynchronizer",synchronizer)?;
        Ok(synchronizer)
    }

    fn typed_hash(&mut self,component:Value)->Result<Value>{
        let key=self.text(self.field(component,"type"))?;
        let id=calcite_items::component_id(key).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","unknown data component"))?;
        let value=self.field(component,"value");
        let data=if key==CUSTOM{
            let tag=Tag::Compound(self.native_compound(self.field(value,"tag"))?);
            calcite_items::decode_component(&calcite_items::Stored,id,&tag).into_result().map_err(|_|Fault::new("java/lang/IllegalArgumentException","invalid custom data"))?
        }else{self.write_component(id,value)?};
        let hash=calcite_items::hash_for_sync(id,&data).map_err(|e|Fault::new("java/lang/IllegalArgumentException",e))?;
        self.boxed("java/lang/Integer",Value::Int(hash))
    }

    pub(super) fn codec_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        if let Some(value)=self.patch_field(m)?{return Ok(Some(value));}
        Ok(Some(match (m.class,m.name){
            (BUFFERS,"STRING_UTF8")=>self.boxed(STREAM,Value::Int(32767))?,
            (BUFFERS,"BOOL"|"BYTE_ARRAY")=>self.named(STREAM,m.name)?,
            ("net/minecraft/core/UUIDUtil","STREAM_CODEC")=>self.named(STREAM,"UUID")?,
            (super::keys::IDENTIFIER,"CODEC")=>self.named(CODEC,m.class)?,
            (CODEC,"PASSTHROUGH")=>self.named(CODEC,m.name)?,
            (CODEC,name)=>return self.primitive_codec(name),
            (super::maps::INDEX,"TYPE")=>{
                let data=self.named(saved::TYPE,"minecraft:maps/last_id")?;
                let id=self.named(super::keys::IDENTIFIER,"minecraft:maps/last_id")?;
                self.put(data,"id",id)?;
                data
            }
            (saved::RESOURCE,name) if let Some(id)=saved::level_resource(name)=>self.named(saved::RESOURCE,id)?,
            (saved::FIX_TYPES,"OPTIONS")=>self.named(saved::FIX_TYPES,m.name)?,
            (super::registry::blocks::STATE,"CODEC")=>self.named(CODEC,m.class)?,
            (NMS_STACK,"CODEC"|"OPTIONAL_CODEC"|"SINGLE_ITEM_CODEC"|"STRICT_CODEC")=>self.named(CODEC,m.name)?,
            (NMS_STACK,"STREAM_CODEC"|"OPTIONAL_STREAM_CODEC")=>self.named(STREAM,m.name)?,
            (JSON_OPS|NBT_OPS,"INSTANCE")=>self.named(m.class,"INSTANCE")?,
            (REFERENCES,name)=>{
                let Some(ty)=calcite_datafix::schema::Ty::named(&name.to_ascii_lowercase())else{return Ok(None)};
                self.named(REFERENCE,ty.name())?
            }
            (REPORTER,"DISCARDING")=>self.named(REPORTER,"DISCARDING")?,
            (CUSTOM_DATA,"EMPTY")=>self.custom_data(&Compound::new())?,
            (DATA_COMPONENTS,name) if m.descriptor=="Lnet/minecraft/core/component/DataComponentType;"=>{
                let key=format!("minecraft:{}",name.to_ascii_lowercase());
                if calcite_data::entry_id("minecraft:data_component_type",&key).is_none(){return Ok(None);}
                self.named(TYPE,&key)?
            }
            _=>return Ok(None)
        }))
    }

    fn decode_palette_item(&mut self,codec:Value,ops:Value,input:Value)->Result<Value>{
        let tag=if self.vm.heap.class(ops)?==JSON_OPS{json_to_tag(&self.encode_data(input)?)}
            else{self.stored_tag(input,0,&mut (16<<20))?};
        let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid palette entry");
        if self.field(codec,"holderClass")!=Value::Null{
            let Tag::String(key)=tag else{return Err(invalid());};
            let registry=self.text(codec)?.to_owned();
            if (self.vm.environment.entry_id)(&registry,&key).is_none(){return Err(invalid());}
            let value=self.named(&self.text(self.field(codec,"holderClass"))?.to_owned(),&key)?;
            return self.named_holder(&registry,&key,value);
        }
        let Tag::Compound(data)=tag else{return Err(invalid());};
        let mut state=calcite_data::Block::from_name(data.string("Name").ok_or_else(invalid)?).ok_or_else(invalid)?.default_state();
        if let Some(props)=data.compound("Properties"){
            for (key,value) in props.iter(){
                let Tag::String(text)=value else{return Err(invalid());};
                state=state.with_named(key,text).ok_or_else(invalid)?;
            }
        }
        self.native_state(state)
    }

    fn sized_stream(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let buffer=arg(args,0)?;
        let limit=self.field(this,"limit").int()?;
        let codecs:Vec<Value>=if self.field(this,"element")!=Value::Null{vec![self.field(this,"element")]}
            else{vec![self.field(this,"keys"),self.field(this,"values")]};
        let too_big=|size:i32|Fault::new("io/netty/handler/codec/DecoderException",format!("{size} elements exceeded max size of: {limit}"));
        if m.name=="decode"{
            let size=self.read_packet(buffer,|reader|reader.varint().map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","missing collection size")))?;
            if size<0||size>limit{return Err(too_big(size));}
            let mut values=Vec::with_capacity(usize::try_from(size).unwrap_or(0).min(4096));
            for _ in 0..size{
                for &codec in &codecs{
                    values.push(self.virtual_call(codec,"decode","(Ljava/lang/Object;)Ljava/lang/Object;",&[buffer])?);
                }
            }
            if codecs.len()==1{return self.allocate("java/util/ArrayList",Data::Values(values));}
            let map=self.virtual_call(self.field(this,"factory"),"apply","(I)Ljava/lang/Object;",&[Value::Int(size)])?;
            for pair in values.chunks_exact(2){
                self.virtual_call(map,"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",pair)?;
            }
            return Ok(map);
        }
        let source=arg(args,1)?;
        let values:Vec<Value>=if codecs.len()==1{self.iterable_items(source)?}
            else{self.pairs(source)?.iter().flat_map(|&(key,value)|[key,value]).collect()};
        let size=i32::try_from(values.len()/codecs.len()).map_err(|_|too_big(i32::MAX))?;
        if size>limit{return Err(Fault::new("io/netty/handler/codec/EncoderException",format!("{size} elements exceeded max size of: {limit}")));}
        let mut bytes=Vec::new();
        calcite_protocol::write_varint(&mut bytes,size);
        self.write_packet_bytes(buffer,&bytes)?;
        for chunk in values.chunks_exact(codecs.len()){
            for (&codec,&value) in codecs.iter().zip(chunk){
                self.virtual_call(codec,"encode","(Ljava/lang/Object;Ljava/lang/Object;)V",&[buffer,value])?;
            }
        }
        Ok(Value::Null)
    }

    fn custom_data(&mut self,data:&Compound)->Result<Value>{
        let tag=self.native_tag(&Tag::Compound(data.clone()))?;
        let object=self.new_object(CUSTOM_DATA)?;
        self.put(object,"tag",tag)?;
        Ok(object)
    }

    fn codec_result(&mut self,result:Result<Value>)->Result<Value>{
        let data=self.new_object(if result.is_ok(){SUCCESS}else{ERROR})?;
        match result{
            Ok(value)=>self.put(data,"value",value)?,
            Err(error) if matches!(error.class.as_str(),"java/lang/IllegalArgumentException"|"java/lang/IllegalStateException"|"java/lang/RuntimeException")=>{
                let message=self.string(error.to_string())?;
                self.put(data,"error",message)?;
            }
            Err(error)=>return Err(error)
        }
        Ok(data)
    }

    fn encode_stack(&mut self,codec:Value,ops:Value,stack:Value)->Result<Value>{
        let item=self.item_data(stack)?;
        let optional=self.text(codec)?=="OPTIONAL_CODEC";
        let data=if item.is_empty()&&optional{Compound::new()}
            else if item.is_empty()||item.amount>99{return Err(Fault::new("java/lang/IllegalArgumentException","invalid item stack"));}
            else{item.to_nbt()?};
        self.codec_output(ops,Tag::Compound(data))
    }

    fn codec_output(&mut self,ops:Value,tag:Tag)->Result<Value>{
        if self.vm.heap.class(ops)?==JSON_OPS{
            let object=self.tag_object(&tag,true)?;
            let json=self.encode_data(object)?;
            self.json_element(json,0)
        }else{self.native_tag(&tag)}
    }

    fn decode_stack(&mut self,codec:Value,ops:Value,input:Value)->Result<Value>{
        let data=if self.vm.heap.class(ops)?==JSON_OPS{
            let Tag::Compound(data)=json_to_tag(&self.encode_data(input)?)else{return Err(Fault::new("java/lang/IllegalArgumentException","expected an item object"))};
            data
        }else{self.native_compound(input)?};
        if data.is_empty()&&self.text(codec)?=="OPTIONAL_CODEC"{return self.empty_native_stack();}
        let item=Item::from_nbt(&data)?;
        let Some(item)=item.canonical().filter(|item|!item.is_empty())else{
            return Err(Fault::new("java/lang/IllegalArgumentException","invalid item stack"));
        };
        self.native_stack(item)
    }

    fn pair(&mut self,first:Value,second:Value)->Result<Value>{
        let pair=self.new_object(PAIR)?;
        self.put(pair,"first",first)?;
        self.put(pair,"second",second)?;
        Ok(pair)
    }

    fn decode_component(&mut self,ops:Value,input:Value)->Result<Value>{
        let tag=if self.vm.heap.class(ops)?==JSON_OPS{json_to_tag(&self.encode_data(input)?)}
            else{self.stored_tag(input,0,&mut (16<<20))?};
        let text=crate::Message::from_tag(&tag);
        self.allocate(super::inventory::NATIVE_COMPONENT,Data::Rich(Box::new(text)))
    }

    pub(super) fn component_map(&mut self,stack:Value)->Result<Value>{
        let current=self.field(stack,"components");
        if current!=Value::Null{return Ok(current);}
        let map=self.new_object(PATCHED)?;
        self.put(map,"stack",stack)?;
        self.put(stack,"components",map)?;
        Ok(map)
    }

    pub(super) fn component_patch(&mut self,map:Value)->Result<Value>{
        let stack=self.field(map,"stack");
        let data=self.item_data(stack)?.components()?;
        let mut entries=Vec::new();
        for key in data.keys(){
            let name=key.strip_prefix('!').unwrap_or(key);
            let ty=self.named(TYPE,name)?;
            let value=if name!=key{Value::Null}else{self.custom_item_data(stack,"get",&[ty])?.unwrap_or_default()};
            entries.push((ty,self.boxed("java/util/Optional",value)?));
        }
        self.allocate("it/unimi/dsi/fastutil/objects/Reference2ObjectOpenHashMap",Data::Map(entries))
    }

    fn vanilla_item_data(&mut self,stack:Value,name:&str,args:&[Value])->Result<Value>{
        use Value::Null;
        let key=self.text(arg(args,0)?)?.to_owned();
        let id=calcite_items::component_id(&key).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","unknown data component"))?;
        let Some(mut item)=self.item_data(stack)?.stack()else{
            return Ok(match name{"has"=>false.into(),"getOrDefault"=>arg(args,1)?,_=>Null});
        };
        let previous=match item.component_by_id(id){
            Some(value)=>{
                let tag=calcite_items::encode_component(id,value);
                self.vanilla_value(&key,&tag)?
            }
            None=>Null,
        };
        Ok(match name{
            "has"=>(previous!=Null).into(),
            "get"=>previous,
            "getOrDefault"=>if previous==Null{arg(args,1)?}else{previous},
            _=>{
                let value=if name=="remove"{Null}else{arg(args,1)?};
                let data=if value==Null{None}else{
                    let tag=self.vanilla_tag(&key,value)?;
                    Some(calcite_items::decode_component(&calcite_items::Stored,id,&tag).into_result()
                        .map_err(|_|Fault::new("java/lang/IllegalArgumentException",format!("invalid value for {key}")))?)
                };
                item.apply_components(&calcite_items::Patch(vec![(id,data)]));
                let item=Item::from_stack(&item).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid component data"))?;
                self.replace_item(stack,item)?;
                previous
            }
        })
    }

    pub(super) fn update_custom_tag(&mut self,tag:Value)->Result<()>{
        let stack=self.field(tag,"itemStack");
        if stack!=Value::Null&&self.field(stack,"liveCustomTag")==tag{
            let mut components=self.item_data(stack)?.components()?;
            components.insert(CUSTOM.to_owned(),Tag::Compound(self.native_compound(tag)?));
            self.set_item_data(stack,&components)?;
            self.put(stack,"liveCustomTag",tag)?;
        }
        Ok(())
    }

    fn custom_item_data(&mut self,stack:Value,name:&str,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let key=arg(args,0)?;
        if self.vm.heap.class(key)?!=TYPE{return Ok(None);}
        if self.text(key)?!=CUSTOM{return self.vanilla_item_data(stack,name,args).map(Some);}
        let mut components=self.item_data(stack)?.components()?;
        let data=components.compound(CUSTOM);
        if name=="has"{return Ok(Some(data.is_some().into()));}
        let previous=if let Some(data)=data{self.custom_data(data)?}else{Null};
        if previous!=Null&&matches!(name,"get"|"getOrDefault"){
            let tag=self.field(previous,"tag");
            self.put(tag,"itemStack",stack)?;
            self.put(stack,"liveCustomTag",tag)?;
        }
        let value=match name{
            "get"=>previous,
            "getOrDefault"=>if previous==Null{arg(args,1)?}else{previous},
            "remove"|"set"=>{
                let value=if name=="remove"{Null}else{arg(args,1)?};
                let data=if value==Null{None}else{Some(Tag::Compound(self.native_compound(self.field(value,"tag"))?))};
                set_tag(&mut components,CUSTOM,data);
                self.set_item_data(stack,&components)?;
                previous
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn codec_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if saved::native(m.class)||m.class==super::MINECRAFT_SERVER{return self.saved_api(m,this,args);}
        if let Some(value)=self.record_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.patch_api(m,this,args)?{return Ok(Some(value));}
        let answer=match (m.class,m.name){
            (PAYLOAD_TYPE,"<init>")=>{
                let id=self.text(first()?)?.to_owned();
                self.object_mut(this)?.data=Data::Text(id);
                self.put(this,"id",first()?)?;
                Null
            }
            (PAYLOAD_TYPE,"id")=>self.field(this,"id"),
            (BUFFERS,"stringUtf8")=>self.boxed(STREAM,first()?)?,
            (BUFFERS,"list")=>{
                let operation=self.new_object(OPERATION)?;
                let limit=if args.is_empty(){Value::Int(i32::MAX)}else{first()?};
                self.put(operation,"limit",limit)?;
                operation
            }
            (STREAM,"apply") if self.vm.heap.class(first()?).ok()==Some(OPERATION)=>{
                let codec=self.new_object(STREAM)?;
                self.put(codec,"element",this)?;
                self.put(codec,"limit",self.field(first()?,"limit"))?;
                codec
            }
            (BUFFERS,"map") if args.len()>=3=>{
                let codec=self.new_object(STREAM)?;
                self.put(codec,"factory",first()?)?;
                self.put(codec,"keys",arg(args,1)?)?;
                self.put(codec,"values",arg(args,2)?)?;
                self.put(codec,"limit",args.get(3).copied().unwrap_or(Value::Int(i32::MAX)))?;
                codec
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.field(this,"element")!=Null||self.field(this,"factory")!=Null=>{
                return self.sized_stream(m,this,args).map(Some);
            }
            (STREAM,"composite") if args.len()>=3&&args.len()%2==1=>{
                let codec=self.new_object(STREAM)?;
                let parts=self.list(args.to_vec())?;
                self.put(codec,"parts",parts)?;
                codec
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.field(this,"parts")!=Null=>{
                let parts=self.vm.heap.values(self.field(this,"parts"))?.to_vec();
                let mut values=Vec::new();
                for pair in parts.chunks_exact(2){
                    if m.name=="decode"{
                        values.push(self.virtual_call(pair[0],"decode","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?);
                    }else{
                        let field=self.virtual_call(pair[1],"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[arg(args,1)?])?;
                        self.virtual_call(pair[0],"encode","(Ljava/lang/Object;Ljava/lang/Object;)V",&[first()?,field])?;
                    }
                }
                if m.name=="decode"{
                    let desc=format!("({})Ljava/lang/Object;","Ljava/lang/Object;".repeat(values.len()));
                    self.virtual_call(parts[parts.len()-1],"apply",&desc,&values)?
                }else{Null}
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.text(this).ok()==Some("BOOL")=>{
                if m.name=="decode"{
                    let value=self.read_packet(first()?,|r|r.bytes(1).map(|v|v[0]!=0).map_err(|_|Fault::invalid("missing boolean")))?;
                    self.boxed("java/lang/Boolean",value.into())?
                }else{
                    self.write_packet_bytes(first()?,&[u8::from(self.field(arg(args,1)?,"value").truth())])?;
                    Null
                }
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.text(this).ok()==Some("UUID")=>{
                if m.name=="decode"{
                    let id=self.read_packet(first()?,|r|r.bytes(16).map(|v|v.iter().fold(0u128,|id,&b|id<<8|u128::from(b))).map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","truncated uuid")))?;
                    self.uuid(id)?
                }else{
                    let id=self.id(arg(args,1)?)?;
                    self.write_packet_bytes(first()?,&id.to_be_bytes())?;
                    Null
                }
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.text(this).ok()==Some("BYTE_ARRAY")=>{
                if m.name=="decode"{
                    let bytes=self.read_packet(first()?,|reader|{
                        let length=usize::try_from(reader.varint().map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","missing byte array length"))?)
                            .map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","negative byte array length"))?;
                        if length>reader.remaining(){
                            return Err(Fault::new("io/netty/handler/codec/DecoderException",format!("ByteArray with size {length} is bigger than allowed {}",reader.remaining())));
                        }
                        reader.bytes(length).map(<[u8]>::to_vec).map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","truncated byte array"))
                    })?;
                    self.allocate("[B",Data::Bytes(bytes))?
                }else{
                    let mut bytes=Vec::new();
                    let data=self.bytes(arg(args,1)?)?;
                    calcite_protocol::write_varint(&mut bytes,i32::try_from(data.len()).map_err(|_|Fault::invalid("byte array too large"))?);
                    bytes.extend_from_slice(data);
                    self.write_packet_bytes(first()?,&bytes)?;
                    Null
                }
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.vm.heap.class(this)?==STREAM&&let Value::Int(limit)=self.field(this,"value")=>{
                let limit=usize::try_from(limit).map_err(|_|Fault::invalid("negative string length"))?;
                if m.name=="decode"{
                    let text=self.read_packet(first()?,|reader|reader.utf(limit).map(|s|s.to_owned()).map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","invalid UTF-8 string")))?;
                    self.string(text)?
                }else{
                    let mut bytes=Vec::new();
                    calcite_protocol::write_utf(&mut bytes,self.text(arg(args,1)?)?,limit)
                        .map_err(|_|Fault::new("io/netty/handler/codec/EncoderException","invalid UTF-8 string"))?;
                    self.write_packet_bytes(first()?,&bytes)?;
                    Null
                }
            }
            (STREAM,"of"|"ofMember")|(PAYLOAD,"codec") if args.len()==2=>{
                let codec=self.new_object(STREAM)?;
                self.put(codec,"member",(m.name!="of").into())?;
                self.put(codec,"encode",first()?)?;
                self.put(codec,"decode",arg(args,1)?)?;
                codec
            }
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.field(this,m.name)!=Null=>{
                let delegate=self.field(this,m.name);
                if m.name=="encode"&&self.field(this,"member").truth(){
                    self.virtual_call(delegate,m.name,m.descriptor,&[arg(args,1)?,first()?])?
                }else{
                    self.virtual_call(delegate,m.name,m.descriptor,args)?
                }
            }
            (HASH_LOADER,"load")=>self.typed_hash(first()?)?,
            (TYPED,"<init>"|"createUnchecked")=>{
                let value=if this==Null{self.new_object(TYPED)?}else{this};
                self.put(value,"type",first()?)?;
                self.put(value,"value",arg(args,1)?)?;
                if this==Null{value}else{Null}
            }
            (TYPED,"type"|"value")=>self.field(this,m.name),
            (STREAM|DECODER|ENCODER,_) if self.vm.heap.class(this).ok()==Some(super::packets::protocol::CODEC)||self.field(this,"packetIndex")!=Value::Null=>return self.protocol_api(m,this,args),
            (STREAM|DECODER|ENCODER,"decode"|"encode") if self.vm.heap.class(this)?==STREAM&&let Some(value)=self.vec_stream(m,this,args)?=>value,
            (STREAM|DECODER,"decode") if self.vm.heap.class(this)?==STREAM=>{
                let stack=self.read_packet(first()?,|reader|calcite_items::ItemStack::read_optional(reader)
                    .map_err(|_|Fault::new("io/netty/handler/codec/DecoderException","invalid item stack")))?;
                match stack.as_ref().and_then(Item::from_stack){
                    Some(item)=>self.native_stack(item)?,
                    None if self.text(this)?=="OPTIONAL_STREAM_CODEC"=>self.empty_native_stack()?,
                    None=>return Err(Fault::new("io/netty/handler/codec/DecoderException","empty item stack"))
                }
            }
            (STREAM|ENCODER,"encode") if self.vm.heap.class(this)?==STREAM=>{
                let stack=self.item_data(arg(args,1)?)?.stack().filter(|s|!s.is_empty());
                if stack.is_none()&&self.text(this)?!="OPTIONAL_STREAM_CODEC"{
                    return Err(Fault::new("io/netty/handler/codec/EncoderException","empty item stack"));
                }
                let mut bytes=Vec::new();
                calcite_items::ItemStack::write_optional(stack.as_ref(),&mut bytes);
                self.write_packet_bytes(first()?,&bytes)?;
                Null
            }
            (FIXERS,"getDataFixer")=>self.named(FIXER,"server")?,
            (REFERENCE,"typeName")=>self.string(self.text(this)?.to_owned())?,
            (DYNAMIC,"<init>")=>{
                self.put(this,"ops",first()?)?;
                self.put(this,"value",arg(args,1)?)?;
                Null
            }
            (DYNAMIC,"getValue"|"getOps")=>self.field(this,if m.name=="getValue"{"value"}else{"ops"}),
            (FIXER,"update")=>{
                let ty=calcite_datafix::schema::Ty::named(self.text(first()?)?).ok_or_else(||Fault::invalid("unknown data fix type"))?;
                let dynamic=arg(args,1)?;
                let ops=self.field(dynamic,"ops");
                let root=self.native_compound(self.field(dynamic,"value"))?;
                let converted=calcite_datafix::upgrade_typed(ty,root,arg(args,2)?.int()?,arg(args,3)?.int()?);
                let output=self.native_tag(&Tag::Compound(converted))?;
                let next=self.new_object(DYNAMIC)?;
                self.put(next,"value",output)?;
                self.put(next,"ops",ops)?;
                next
            }
            (CUSTOM_DATA,"<init>")=>{
                let tag=first()?;
                self.put(this,"tag",tag)?;
                Null
            }
            (CUSTOM_DATA,"of")=>{
                let data=self.native_compound(first()?)?;
                self.custom_data(&data)?
            }
            (CUSTOM_DATA,"copyTag"|"getUnsafe"|"isEmpty"|"size"|"contains")=>{
                let tag=self.field(this,"tag");
                match m.name{
                    "getUnsafe"=>tag,
                    "isEmpty"=>self.pairs(tag)?.is_empty().into(),
                    "size"=>Value::Int(self.pairs(tag)?.len() as i32),
                    "contains"=>{
                        let name=first()?;
                        self.pairs(tag)?.iter().any(|&(key,_)|self.equal(key,name)).into()
                    }
                    _=>{
                        let data=self.native_compound(tag)?;
                        self.native_tag(&Tag::Compound(data))?
                    }
                }
            }
            (CUSTOM_DATA,"set") if args.len()==3=>{
                let data=self.native_compound(args[2])?;
                let obj=if data.is_empty(){Null}else{self.custom_data(&data)?};
                self.custom_item_data(args[1],"set",&[args[0],obj])?;
                Null
            }
            (super::registry::game::PROVIDER|super::registry::game::ACCESS|super::registry::game::FROZEN,"createSerializationContext")=>{
                let ops=first()?;
                let wrapper=self.new_object(self.vm.heap.class(ops)?.to_owned().as_str())?;
                self.put(wrapper,"registryAccess",this)?;
                wrapper
            }
            (JSON_OPS,"emptyMap")=>self.json_element(serde_json::json!({}),0)?,
            (JSON_OPS,"empty")=>self.json_element(serde_json::Value::Null,0)?,
            (NBT_OPS,"emptyMap")=>self.native_tag(&Tag::Compound(Compound::new()))?,
            (CODEC|VALUE_ENCODER,"encodeStart"|"encode")=>{
                let (ops,stack)=if m.name=="encodeStart"{(first()?,arg(args,1)?)}else{(arg(args,1)?,first()?)};
                let result=if self.built_codec(this){
                    self.write_codec(this,stack,0).and_then(|tag|self.codec_output(ops,tag))
                }else{self.encode_stack(this,ops,stack)};
                self.codec_result(result)?
            }
            (CODEC|VALUE_DECODER,"parse"|"decode") if self.text(this).ok()==Some(super::inventory::NATIVE_COMPONENT)=>{
                let input=arg(args,1)?;
                let result=self.decode_component(first()?,input);
                let result=match result{
                    Ok(component) if m.name=="decode"=>self.pair(component,input),
                    other=>other,
                };
                self.codec_result(result)?
            }
            (CODEC|VALUE_DECODER,"parse"|"decode")=>{
                let input=arg(args,1)?;
                let result=if self.built_codec(this){self.parse_record(this,first()?,input)}
                else if self.field(this,"holderClass")!=Null||self.text(this).ok()==Some(super::registry::blocks::STATE){
                    self.decode_palette_item(this,first()?,input)
                }else{self.decode_stack(this,first()?,input)};
                let result=match result{
                    Ok(stack) if m.name=="decode"=>self.pair(stack,input),
                    other=>other,
                };
                self.codec_result(result)?
            }
            (PAIR,"<init>")=>{
                self.put(this,"first",first()?)?;
                self.put(this,"second",arg(args,1)?)?;
                Null
            }
            (PAIR,"of")=>self.pair(first()?,arg(args,1)?)?,
            (PAIR,"getFirst"|"getSecond")=>self.field(this,if m.name=="getFirst"{"first"}else{"second"}),
            (PAIR,"swap")=>{
                let (a,b)=(self.field(this,"first"),self.field(this,"second"));
                self.pair(b,a)?
            }
            (RESULT,"success")=>self.codec_result(Ok(first()?))?,
            (RESULT,"error") if this==Null=>{
                let message=self.virtual_call(first()?,"get","()Ljava/lang/Object;",&[])?;
                let result=self.new_object(ERROR)?;
                self.put(result,"error",message)?;
                result
            }
            (SUCCESS,"value")=>self.field(this,"value"),
            (ERROR,"message")=>self.field(this,"error"),
            (RESULT|SUCCESS|ERROR,"result"|"error"|"resultOrPartial")=>{
                let error=self.field(this,"error");
                if error!=Null&&m.name=="resultOrPartial"&&!args.is_empty(){
                    self.virtual_call(first()?,"accept","(Ljava/lang/Object;)V",&[error])?;
                }
                let value=if m.name=="error"{if error==Null{Null}else{this}}else{self.field(this,"value")};
                self.boxed("java/util/Optional",value)?
            }
            (RESULT|SUCCESS|ERROR,"getOrThrow"|"getPartialOrThrow")=>{
                let error=self.field(this,"error");
                if error!=Null{
                    if let Some(&factory)=args.first(){
                        let throwable=self.virtual_call(factory,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[error])?;
                        return Err(self.throwable(throwable)?);
                    }
                    return Err(Fault::new("java/lang/IllegalStateException",self.text(error)?));
                }
                self.field(this,"value")
            }
            (RESULT|SUCCESS|ERROR,"isSuccess"|"isError")=>((self.field(this,"error")==Null)==(m.name=="isSuccess")).into(),
            (NMS_STACK,"getComponents")=>self.component_map(this)?,
            (_,"get"|"getOrDefault"|"has"|"remove"|"set") if self.vm.heap.class(this).ok()==Some(PATCHED)
                &&m.descriptor.starts_with("(Lnet/minecraft/core/component/DataComponentType;")=>return self.custom_item_data(self.field(this,"stack"),m.name,args),
            (_,"get"|"getOrDefault"|"has"|"remove"|"set") if self.vm.heap.class(this).ok()==Some(NMS_STACK)
                &&m.descriptor.starts_with("(Lnet/minecraft/core/component/DataComponentType;")=>return self.custom_item_data(this,m.name,args),
            _=>return Ok(None)
        };
        Ok(Some(answer))
    }
}
