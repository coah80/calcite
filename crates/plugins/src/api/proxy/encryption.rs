use super::protocol::SERVER;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use rsa::pkcs8::DecodePrivateKey;

const UTILS:&str="com/velocitypowered/proxy/crypto/EncryptionUtils";
pub(super) const BUNGEE_UTIL:&str="net/md_5/bungee/EncryptionUtil";
const GENERATOR:&str="java/security/KeyPairGenerator";
pub(super) const RESPONSE:&str="com/velocitypowered/proxy/protocol/packet/EncryptionResponsePacket";
const BUNGEE_RESPONSE:&str="net/md_5/bungee/protocol/packet/EncryptionResponse";

pub(super) fn native(class:&str)->bool{matches!(class,UTILS|RESPONSE|BUNGEE_UTIL|BUNGEE_RESPONSE)}

impl Execution<'_>{
    fn proxy_key_pair(&mut self,bits:Value)->Result<Value>{
        let rsa=self.vm.heap.intern("RSA")?;
        let get=Member::new(GENERATOR,"getInstance","(Ljava/lang/String;)Ljava/security/KeyPairGenerator;");
        let generator=self.invoke(get,None,&[rsa],true)?;
        self.virtual_call(generator,"initialize","(I)V",&[bits])?;
        self.virtual_call(generator,"generateKeyPair","()Ljava/security/KeyPair;",&[])
    }

    pub(super) fn proxy_server_key_pair(&mut self,server:Value)->Result<Value>{
        let mut pair=self.field(server,"serverKeyPair");
        if pair==Value::Null{
            pair=self.proxy_key_pair(Value::Int(1024))?;
            self.put(server,"serverKeyPair",pair)?;
        }
        Ok(pair)
    }

    fn read_encryption_response(&mut self,packet:Value,input:Value,version:i32)->Result<()>{
        let (secret,token,salt)=self.read_packet(input,|reader|{
            let invalid=|_|Fault::new("io/netty/handler/codec/DecoderException","invalid encryption response");
            let array=|reader:&mut calcite_protocol::Reader<'_>,max|{
                if version<47{
                    let len=usize::from(reader.u16().map_err(invalid)?);
                    if len>max{return Err(Fault::new("io/netty/handler/codec/DecoderException","oversized encryption response"));}
                    Ok(reader.bytes(len).map_err(invalid)?.to_vec())
                }else{Ok(reader.byte_array(max).map_err(invalid)?.to_vec())}
            };
            let secret=array(reader,128)?;
            let salt=if (759..761).contains(&version)&&!reader.bool().map_err(invalid)?{
                Value::Long(reader.i64().map_err(invalid)?)
            }else{Value::Null};
            Ok((secret,array(reader,if version>=759{256}else{128})?,salt))
        })?;
        let secret=self.allocate("[B",Data::Bytes(secret))?;
        let token=self.allocate("[B",Data::Bytes(token))?;
        self.put(packet,"sharedSecret",secret)?;
        self.put(packet,"verifyToken",token)?;
        self.put(packet,"salt",salt)
    }

    fn write_encryption_response(&mut self,packet:Value,output:Value,version:i32)->Result<()>{
        let mut bytes=Vec::new();
        for key in ["sharedSecret","verifyToken"]{
            if key=="verifyToken"&&(759..761).contains(&version){
                let salt=self.field(packet,"salt");
                bytes.push(u8::from(salt==Value::Null));
                if salt!=Value::Null{bytes.extend_from_slice(&salt.long()?.to_be_bytes());}
            }
            let value=self.field(packet,key);
            let data=if value==Value::Null{&[][..]}else{self.bytes(value)?};
            if version<47{bytes.extend_from_slice(&(data.len() as u16).to_be_bytes());}
            else{calcite_protocol::write_varint(&mut bytes,data.len() as i32);}
            bytes.extend_from_slice(data);
        }
        self.write_packet_bytes(output,&bytes)
    }

    pub(super) fn proxy_encryption(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (SERVER,"getServerKeyPair")=>self.proxy_server_key_pair(this)?,
            (UTILS,"createRsaKeyPair")=>self.proxy_key_pair(first()?)?,
            (UTILS,"decryptRsa")=>{
                let private=self.virtual_call(first()?,"getPrivate","()Ljava/security/PrivateKey;",&[])?;
                self.charge(100_000)?;
                let key=rsa::PrivateKey::from_pkcs8_der(self.bytes(private)?)
                    .map_err(|_|Fault::new("java/security/InvalidKeyException","invalid RSA private key"))?;
                let data=key.pkcs1v15_decrypt(self.bytes(arg(args,1)?)?)
                    .map_err(|_|Fault::new("javax/crypto/BadPaddingException","invalid RSA ciphertext"))?;
                self.allocate("[B",Data::Bytes(data))?
            }
            (RESPONSE|BUNGEE_RESPONSE,"<init>")=>{
                for (key,&value) in ["sharedSecret","verifyToken"].iter().zip(args){self.put(this,key,value)?;}
                Null
            }
            (RESPONSE|BUNGEE_RESPONSE,"getSharedSecret"|"getVerifyToken")=>{
                let value=self.field(this,if m.name=="getSharedSecret"{"sharedSecret"}else{"verifyToken"});
                let bytes=if value==Null{Vec::new()}else{self.bytes(value)?.to_vec()};
                self.allocate("[B",Data::Bytes(bytes))?
            }
            (RESPONSE,"getSalt")=>{
                let salt=self.field(this,"salt");
                if salt==Null{return Err(Fault::new("io/netty/handler/codec/DecoderException","encryption response has no salt"));}
                salt
            }
            (RESPONSE,"encode"|"decode")=>{
                let version=self.virtual_call(arg(args,2)?,"getProtocol","()I",&[])?.int()?;
                if m.name=="decode"{self.read_encryption_response(this,first()?,version)?;}
                else{self.write_encryption_response(this,first()?,version)?;}
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
