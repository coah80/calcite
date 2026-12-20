use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const UTILS:&str="com/velocitypowered/proxy/protocol/ProtocolUtils";
const DEFINED:&str="net/md_5/bungee/protocol/DefinedPacket";
const NATIVES:&str="com/velocitypowered/natives/util/Natives";
const LOADER:&str="com/velocitypowered/natives/util/NativeCodeLoader";
const COMPRESSOR:&str="com/velocitypowered/natives/compression/VelocityCompressor";
const FACTORY:&str="com/velocitypowered/natives/compression/VelocityCompressorFactory";
const JAVA_CIPHER:&str="com/velocitypowered/natives/encryption/JavaVelocityCipher";
const CIPHER_FACTORY:&str="com/velocitypowered/natives/encryption/VelocityCipherFactory";
const ARGUMENTS:&str="com/velocitypowered/proxy/protocol/packet/brigadier/ArgumentPropertyRegistry";
const ARGUMENT:&str="com/velocitypowered/proxy/protocol/packet/brigadier/ArgumentIdentifier";
const VERSION_SET:&str="com/velocitypowered/proxy/protocol/packet/brigadier/ArgumentIdentifier$VersionSet";
const SERIALIZER:&str="com/velocitypowered/proxy/protocol/packet/brigadier/ArgumentPropertySerializer";
pub(super) const LOGIN_MESSAGE:&str="com/velocitypowered/proxy/protocol/packet/LoginPluginMessagePacket";
pub(super) const MESSAGE:&str="com/velocitypowered/proxy/protocol/packet/PluginMessagePacket";
const MESSAGE_UTIL:&str="com/velocitypowered/proxy/protocol/util/PluginMessageUtil";

pub(super) fn native(class:&str)->bool{
    matches!(class,super::super::adventure::LEGACY|UTILS|DEFINED|NATIVES|LOADER|COMPRESSOR|FACTORY|JAVA_CIPHER|CIPHER_FACTORY|ARGUMENTS|ARGUMENT|VERSION_SET|SERIALIZER|LOGIN_MESSAGE|MESSAGE|MESSAGE_UTIL)
}

impl Execution<'_>{
    pub(super) fn proxy_codec_field(&mut self,m:Member<'_>)->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (NATIVES,"compress"|"cipher")=>self.named(LOADER,m.name)?,
            (JAVA_CIPHER,"FACTORY")=>self.named(CIPHER_FACTORY,"cipher")?,
            _=>return Ok(None)
        }))
    }

    pub(super) fn proxy_codec(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let second=||arg(args,1);
        let decode=|_|Fault::new("io/netty/handler/codec/DecoderException","invalid packet data");
        let result=match (m.class,m.name){
            (LOADER,"get")=>if self.text(this)?=="compress"{self.named(FACTORY,"compress")?}else{self.named(CIPHER_FACTORY,"cipher")?},
            (FACTORY,"create")=>{
                if !(-1..=9).contains(&first()?.int()?){return Err(Fault::new("java/lang/IllegalArgumentException","invalid compression level"));}
                let compressor=self.new_object(COMPRESSOR)?;
                self.put(compressor,"level",first()?)?;
                compressor
            }
            (COMPRESSOR,"preferredBufferType")=>self.velocity_constant(super::protocol::BUFFER,"HEAP_PREFERRED")?,
            (COMPRESSOR,"close")=>{self.put(this,"closed",true.into())?;Null}
            (COMPRESSOR,"deflate"|"inflate")=>{
                use std::io::{Read,Write};
                if self.field(this,"closed").truth(){return Err(Fault::new("java/lang/IllegalStateException","compressor closed"));}
                let input=self.packet_contents(first()?)?;
                let consumed=input.len();
                let fail=|e:std::io::Error|Fault::new("java/util/zip/DataFormatException",e.to_string());
                let output=if m.name=="deflate"{
                    let level=self.field(this,"level").int()?;
                    let level=if level<0{flate2::Compression::default()}else{flate2::Compression::new(level as u32)};
                    let mut encoder=flate2::write::ZlibEncoder::new(Vec::new(),level);
                    encoder.write_all(input).map_err(fail)?;
                    encoder.finish().map_err(fail)?
                }else{
                    let max=arg(args,2)?.int()? as usize;
                    if max>calcite_protocol::MAX_UNCOMPRESSED{return Err(Fault::invalid("invalid decompression size"));}
                    let mut data=Vec::new();
                    flate2::read::ZlibDecoder::new(input).take(max as u64+1).read_to_end(&mut data).map_err(fail)?;
                    if data.len()!=max{return Err(Fault::new("java/util/zip/DataFormatException","unexpected inflated size"));}
                    data
                };
                self.charge(consumed+output.len())?;
                self.write_packet_bytes(second()?,&output)?;
                self.virtual_call(first()?,"skipBytes","(I)Lio/netty/buffer/ByteBuf;",&[Int(consumed as i32)])?;
                Null
            }
            (ARGUMENT,"mapSet")=>{
                let mapping=self.new_object(VERSION_SET)?;
                self.put(mapping,"version",first()?)?;
                self.put(mapping,"id",second()?)?;
                mapping
            }
            (ARGUMENT,"id")=>{
                let identifier=self.allocate(ARGUMENT,Data::Text(self.text(first()?)?.to_owned()))?;
                self.put(identifier,"versions",second()?)?;
                identifier
            }
            (ARGUMENTS,"register")=>{
                let registry=self.named(ARGUMENTS,"arguments")?;
                let key=self.text(first()?)?.to_owned();
                self.put(first()?,"type",second()?)?;
                self.put(first()?,"serializer",arg(args,2)?)?;
                self.put(registry,&key,first()?)?;
                Null
            }
            (LOGIN_MESSAGE,"<init>")=>{
                for (&value,key) in args.iter().zip(["id","channel","content"]){self.put(this,key,value)?;}
                Null
            }
            (LOGIN_MESSAGE,"getId")=>self.field(this,"id"),
            (MESSAGE|LOGIN_MESSAGE,"retain"|"release"|"refCnt")=>{
                let result=self.virtual_call(self.field(this,"content"),m.name,match (m.name,args.is_empty()){("retain",true)=>"()Lio/netty/buffer/ByteBuf;",("retain",false)=>"(I)Lio/netty/buffer/ByteBuf;",_=>m.descriptor},args)?;
                if m.name=="retain"{this}else{result}
            }
            (MESSAGE,"<init>")=>{
                if !args.is_empty(){self.put(this,"channel",first()?)?;self.put(this,"content",second()?)?;}
                Null
            }
            (MESSAGE|LOGIN_MESSAGE,"content"|"getChannel")=>self.field(this,if m.name=="content"{"content"}else{"channel"}),
            (MESSAGE_UTIL,"isModList")=>{
                let packet=first()?;
                (self.text(self.field(packet,"channel"))?=="FML|HS"&&self.packet_contents(self.field(packet,"content"))?.first()==Some(&2)).into()
            }
            (MESSAGE_UTIL,"isMcBrand")=>matches!(self.text(self.field(first()?,"channel"))?,"MC|Brand"|"minecraft:brand").into(),
            (UTILS,"getJsonChatSerializer")=>{
                let legacy=self.virtual_call(first()?,"getProtocol","()I",&[])?.int()?<735;
                self.named("net/kyori/adventure/text/serializer/gson/GsonComponentSerializer",if legacy{"colorDownsamplingGson"}else{"gson"})?
            }
            (UTILS,"varIntBytes")=>Int(calcite_protocol::varint_size(first()?.int()?) as i32),
            (UTILS|DEFINED,"readVarInt")=>Int(self.read_packet(first()?,|reader|reader.varint().map_err(decode))?),
            (UTILS|DEFINED,"readString")=>{
                let max=args.get(1).copied().unwrap_or(Int(32767)).int()?;
                if max<0{return Err(Fault::invalid("negative string length"));}
                let value=self.read_packet(first()?,|reader|reader.utf(max as usize).map_err(decode))?;
                self.string(value)?
            }
            (UTILS,"readUuid")=>{
                let id=self.read_packet(first()?,|reader|reader.uuid().map_err(decode))?;
                self.uuid(id)?
            }
            (UTILS|DEFINED,"writeVarInt"|"writeString"|"writeUuid"|"writeByteArray")=>{
                let (out,value)=if m.class==DEFINED{(second()?,first()?)}else{(first()?,second()?)};
                let mut bytes=Vec::new();
                match m.name{
                    "writeVarInt"=>calcite_protocol::write_varint(&mut bytes,value.int()?),
                    "writeString"=>calcite_protocol::write_utf(&mut bytes,&self.describe(value,"")?,32767).map_err(|_|Fault::invalid("oversized packet string"))?,
                    "writeUuid"=>bytes.extend(self.id(value)?.to_be_bytes()),
                    _=>{
                        let data=self.bytes(value)?;
                        calcite_protocol::write_varint(&mut bytes,data.len() as i32);
                        bytes.extend_from_slice(data);
                    }
                }
                self.write_packet_bytes(out,&bytes)?;
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
