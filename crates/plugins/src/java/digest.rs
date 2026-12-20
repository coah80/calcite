use sha2::{Digest, digest::common::hazmat::SerializableState};

use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

const FUNCTION:&str="com/google/common/hash/HashFunction";
const HASH:&str="com/google/common/hash/HashCode";
const HASHER:&str="com/google/common/hash/Hasher";
const DIGEST:&str="java/security/MessageDigest";
const HEX:&str="java/util/HexFormat";

#[derive(Clone,Copy)]
enum Algorithm { Sha1, Sha224, Sha256, Sha384, Sha512, Crc32, Crc32c, Md5 }

fn algorithm(name:&str)->Result<Algorithm>{
    Ok(if name.eq_ignore_ascii_case("SHA")||name.eq_ignore_ascii_case("SHA-1")||name.eq_ignore_ascii_case("SHA1"){Algorithm::Sha1}
    else if name.eq_ignore_ascii_case("SHA-224")||name.eq_ignore_ascii_case("SHA224"){Algorithm::Sha224}
    else if name.eq_ignore_ascii_case("SHA-256")||name.eq_ignore_ascii_case("SHA256"){Algorithm::Sha256}
    else if name.eq_ignore_ascii_case("SHA-384")||name.eq_ignore_ascii_case("SHA384"){Algorithm::Sha384}
    else if name.eq_ignore_ascii_case("SHA-512")||name.eq_ignore_ascii_case("SHA512"){Algorithm::Sha512}
    else if name.eq_ignore_ascii_case("CRC32"){Algorithm::Crc32}
    else if name.eq_ignore_ascii_case("CRC32C"){Algorithm::Crc32c}
    else if name.eq_ignore_ascii_case("MD5")||name.eq_ignore_ascii_case("MD-5"){Algorithm::Md5}
    else{return Err(Fault::new("java/security/NoSuchAlgorithmException",name))})
}

fn sha_chunk<D:Digest+SerializableState>(state:&mut Vec<u8>,input:&[u8],finish:bool)->Result<()>{
    let invalid=||Fault::invalid("invalid message digest state");
    let mut digest=if state.is_empty(){D::new()}else{
        D::deserialize(state.as_slice().try_into().map_err(|_|invalid())?).map_err(|_|invalid())?
    };
    digest.update(input);
    state.clear();
    if finish{state.extend_from_slice(&digest.finalize());}
    else{state.extend_from_slice(&digest.serialize());}
    Ok(())
}

impl Algorithm {
    fn chunk(self,state:&mut Vec<u8>,input:&[u8],finish:bool)->Result<()>{
        match self{
            Self::Sha1=>sha_chunk::<sha1::Sha1>(state,input,finish),
            Self::Sha224=>sha_chunk::<sha2::Sha224>(state,input,finish),
            Self::Sha256=>sha_chunk::<sha2::Sha256>(state,input,finish),
            Self::Sha384=>sha_chunk::<sha2::Sha384>(state,input,finish),
            Self::Sha512=>sha_chunk::<sha2::Sha512>(state,input,finish),
            Self::Crc32|Self::Crc32c=>{
                let previous=if state.is_empty(){0}else{u32::from_le_bytes(state.as_slice().try_into().map_err(|_|Fault::invalid("invalid CRC state"))?)};
                let next=if matches!(self,Self::Crc32c){calcite_java_core::crc32c::update(previous,input)}else{
                    let mut hasher=crc32fast::Hasher::new_with_initial(previous);
                    hasher.update(input);
                    hasher.finalize()
                };
                state.clear();
                state.extend_from_slice(&next.to_le_bytes());
                Ok(())
            }
            Self::Md5=>{
                use md5::Digest as _;
                if finish{
                    let digest=md5::Md5::new().chain_update(&*state).chain_update(input).finalize();
                    *state=digest.to_vec();
                }else{state.extend_from_slice(input);}
                Ok(())
            }
        }
    }
}

pub(crate) fn bytes(name:&str,input:&[u8])->Result<Vec<u8>>{
    let mut state=Vec::new();
    algorithm(name)?.chunk(&mut state,input,true)?;
    Ok(state)
}

pub(super) fn hex(input:&[u8])->String{
    const DIGITS:&[u8;16]=b"0123456789abcdef";
    let mut out=String::with_capacity(input.len()*2);
    for &b in input{
        out.push(DIGITS[(b>>4) as usize] as char);
        out.push(DIGITS[(b&15) as usize] as char);
    }
    out
}

impl Execution<'_>{
    pub(super) fn update_digest(&mut self,digest:Value,bytes:&[u8])->Result<()>{
        let mac=self.vm.heap.class(digest)?=="javax/crypto/Mac";
        let kind=if mac{None}else{Some(algorithm(self.text(self.field(digest,"algorithm"))?)?)};
        if matches!(kind,None|Some(Algorithm::Md5)){
            if self.bytes(digest)?.len().saturating_add(bytes.len())>super::io::MAX_TRANSFER{
                return Err(Fault::new("java/lang/OutOfMemoryError","buffered authentication input exceeds limit"));
            }
            self.vm.heap.reserve(bytes.len())?;
        }else if self.bytes(digest)?.is_empty(){self.vm.heap.reserve(256)?;}
        if !mac{self.charge(bytes.len()/16)?;}
        let Data::Bytes(state)=&mut self.object_mut(digest)?.data else{return Err(Fault::null());};
        if let Some(kind)=kind{kind.chunk(state,bytes,false)}else{state.extend_from_slice(bytes);Ok(())}
    }

    pub(super) fn hash_code(&mut self,func:Value,input:&[u8])->Result<Value>{
        self.charge(input.len()/16)?;
        let digest=bytes(self.text(func)?,input)?;
        self.hash_value(digest)
    }

    fn hash_value(&mut self,digest:Vec<u8>)->Result<Value>{
        let code=self.allocate(HASH,Data::Text(hex(&digest)))?;
        let array=self.allocate("[B",Data::Bytes(digest))?;
        self.put(code,"bytes",array)?;
        Ok(code)
    }

    pub(super) fn digests(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Null,Int};
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            ("com/google/common/hash/Hashing","crc32c"|"crc32"|"md5"|"sha1"|"sha256"|"sha384"|"sha512")=>self.named(FUNCTION,m.name)?,
            (FUNCTION,"newHasher")|(DIGEST,"getInstance")=>{
                let name=if this==Null{first()?}else{this};
                algorithm(self.text(name)?)?;
                let digest=self.allocate(if this==Null{DIGEST}else{HASHER},Data::Bytes(Vec::new()))?;
                self.put(digest,"algorithm",name)?;
                digest
            }
            (FUNCTION,"hashInt"|"hashLong"|"hashUnencodedChars")=>{
                let bytes=if m.name=="hashUnencodedChars"{
                    self.text(first()?)?.encode_utf16().flat_map(u16::to_le_bytes).collect()
                }else{
                    let mut bytes=super::binary::encode_number(&m.name[4..],first()?)?;
                    bytes.reverse();
                    bytes
                };
                self.hash_code(this,&bytes)?
            }
            (FUNCTION,"hashBytes")=>{
                let input=self.digest_slice(args)?.to_vec();
                self.hash_code(this,&input)?
            }
            (FUNCTION,"hashString")=>{
                let input=super::charset::encode(self.text(first()?)?,self.text(arg(args,1)?)?)?;
                self.hash_code(this,&input)?
            }
            (HASH,"asInt"|"asLong"|"padToLong")=>{
                let bytes=self.bytes(self.field(this,"bytes"))?;
                let need=if m.name=="asInt"{4}else{8};
                if bytes.len()<need&&m.name!="padToLong"{return Err(Fault::new("java/lang/IllegalStateException","hash too short"));}
                let mut raw=[0u8;8];
                let n=bytes.len().min(need);
                raw[..n].copy_from_slice(&bytes[..n]);
                let value=i64::from_le_bytes(raw);
                if need==4{Int(value as i32)}else{Value::Long(value)}
            }
            (HASH,"asBytes")=>self.allocate("[B",Data::Bytes(self.bytes(self.field(this,"bytes"))?.to_vec()))?,
            (HASH,"bits")=>Int(self.text(this)?.len() as i32*4),
            (FUNCTION,"bits")=>Int(bytes(self.text(this)?,&[])?.len() as i32*8),
            (DIGEST,"isEqual")=>{
                use subtle::ConstantTimeEq;
                let (a,b)=(first()?,arg(args,1)?);
                (a==b || a!=Null && b!=Null && bool::from(self.bytes(a)?.ct_eq(self.bytes(b)?))).into()
            }
            (DIGEST,"getAlgorithm")=>self.field(this,"algorithm"),
            (DIGEST,"getDigestLength")=>Int(bytes(self.text(self.field(this,"algorithm"))?,&[])?.len() as i32),
            (DIGEST,"reset")=>{self.object_mut(this)?.data=Data::Bytes(Vec::new()); Null}
            (DIGEST,"update"|"digest")|(HASHER,"putByte"|"putBytes"|"putBoolean"|"putChar"|"putShort"|"putInt"|"putLong"|"putFloat"|"putDouble"|"putString"|"putUnencodedChars"|"hash") if m.name!="digest"||args.len()<=1=>{
                if let Some(&value)=args.first(){
                    let data=match m.name{
                        "putString"=>super::charset::encode(self.text(value)?,self.text(arg(args,1)?)?)?,
                        "putUnencodedChars"=>self.text(value)?.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                        "putBytes"|"update"|"digest"=>self.digest_input(args)?,
                        _=>{
                            let mut bytes=super::binary::encode_number(&m.name[3..],value)?;
                            bytes.reverse();
                            bytes
                        }
                    };
                    self.update_digest(this,&data)?;
                }
                if matches!(m.name,"hash"|"digest"){
                    let kind=algorithm(self.text(self.field(this,"algorithm"))?)?;
                    let Data::Bytes(state)=&mut self.object_mut(this)?.data else{return Err(Fault::null())};
                    kind.chunk(state,&[],true)?;
                    let digest=std::mem::take(state);
                    if m.name=="hash"{self.hash_value(digest)?}else{self.allocate("[B",Data::Bytes(digest))?}
                }else if m.result()=="V"{Null}else{this}
            }
            (HEX,"fromHexDigitsToLong"|"fromHexDigits")=>{
                let digits=self.text(first()?)?.encode_utf16().collect::<Vec<_>>();
                let (from,to)=if args.len()==1{(0,digits.len())}else{(arg(args,1)?.int()? as usize,arg(args,2)?.int()? as usize)};
                let digits=digits.get(from..to).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid hex range"))?;
                let long=m.name=="fromHexDigitsToLong";
                let invalid=||Fault::new("java/lang/NumberFormatException","invalid hexadecimal digits");
                if digits.len()>if long{16}else{8}{return Err(invalid());}
                let mut value=0u64;
                for &digit in digits{
                    let nibble=char::from_u32(digit.into()).and_then(|c|c.to_digit(16)).ok_or_else(invalid)?;
                    value=(value<<4)|u64::from(nibble);
                }
                if long{Value::Long(value as i64)}else{Int(value as i32)}
            }
            (HEX,"of"|"withLowerCase"|"withUpperCase")=>self.named(HEX,if m.name=="withUpperCase"{"upper"}else{"lower"})?,
            (HEX,"parseHex")=>{
                let input=self.text(first()?)?;
                let (from,to)=if args.len()==1{(0,input.len())}else{(arg(args,1)?.int()? as usize,arg(args,2)?.int()? as usize)};
                let input=input.get(from..to).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid hex range"))?;
                if !input.len().is_multiple_of(2)||!input.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Fault::invalid("invalid hexadecimal digits"));}
                let bytes=input.as_bytes().chunks_exact(2).map(|v|((v[0] as char).to_digit(16).unwrap()*16+(v[1] as char).to_digit(16).unwrap()) as u8).collect();
                self.allocate("[B",Data::Bytes(bytes))?
            }
            (HEX,"formatHex") if args.len()==1=>{
                let mut result=hex(self.bytes(first()?)?);
                if self.text(this)?=="upper"{result.make_ascii_uppercase();}
                self.string(result)?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn checksum_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let previous=self.field(this,"checksum").int().unwrap_or_default() as u32;
        let next=match m.name{
            "getValue"=>return Ok(Some(Value::Long(previous.into()))),
            "reset"|"<init>"=>0,
            "update"=>{
                let mut byte=[0u8];
                let mut buffer=None;
                let slice=match arg(args,0)?{
                    Value::Int(v)=>{byte[0]=v as u8;&byte[..]}
                    value if m.descriptor.starts_with("(Ljava/nio/ByteBuffer;")=>{
                        buffer=Some((value,self.field(value,"limit")));
                        self.buffer_segment(value)?
                    }
                    _=>self.digest_slice(args)?,
                };
                let size=slice.len();
                let next=if self.vm.heap.class(this)?=="java/util/zip/CRC32C"{
                    calcite_java_core::crc32c::update(previous,slice)
                }else{
                    let mut hasher=crc32fast::Hasher::new_with_initial(previous);
                    hasher.update(slice);
                    hasher.finalize()
                };
                self.charge(size/16)?;
                if let Some((value,end))=buffer{self.put(value,"position",end)?;}
                next
            }
            _=>return Ok(None)
        };
        self.put(this,"checksum",Value::Int(next as i32))?;
        Ok(Some(Value::Null))
    }

    pub(super) fn digest_input(&mut self,args:&[Value])->Result<Vec<u8>>{
        match arg(args,0)?{
            Value::Int(n)=>Ok(vec![n as u8]),
            value if self.vm.heap.class(value)?=="java/nio/ByteBuffer"=>{
                let bytes=self.buffer_segment(value)?.to_vec();
                self.put(value,"position",self.field(value,"limit"))?;
                Ok(bytes)
            }
            _=>Ok(self.digest_slice(args)?.to_vec())
        }
    }

    pub(super) fn digest_slice(&self,args:&[Value])->Result<&[u8]>{
        let input=self.bytes(arg(args,0)?)?;
        if args.len()==1{return Ok(input);}
        let start=arg(args,1)?.int()? as usize;
        let count=arg(args,2)?.int()? as usize;
        input.get(start..start.saturating_add(count)).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid byte range"))
    }
}

#[cfg(test)]
#[test]
fn digest_equality_and_unsigned_hex() -> Result<()> {
    let mut plugins = crate::vm::test_plugins();
    let mut vm = Execution::new(&mut plugins, None, 0);
    let data = bytes("SHA-256", b"abc")?;
    let a = vm.allocate("[B", Data::Bytes(data.clone()))?;
    let b = vm.allocate("[B", Data::Bytes(data))?;
    let c = vm.allocate("[B", Data::Bytes(bytes("SHA-256", b"xyz")?))?;
    for (other, expected) in [(a, true), (b, true), (c, false), (Value::Null, false)] {
        let equal = vm.invoke(Member::new(DIGEST, "isEqual", "([B[B)Z"), None, &[a, other], false)?;
        assert_eq!(equal.truth(), expected);
    }
    let integer = vm.new_object(super::decimal::INTEGER)?;
    vm.virtual_call(integer, "<init>", "(I[B)V", &[Value::Int(1), a])?;
    let hash = vm.string_format("%066x", &[integer])?;
    assert_eq!(vm.text(hash)?, "00ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    Ok(())
}
