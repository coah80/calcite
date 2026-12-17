use p256::{
    ecdsa::{Signature,SigningKey,VerifyingKey,signature::{Signer,Verifier}},
    elliptic_curve::Generate,
    pkcs8::{DecodePrivateKey,DecodePublicKey,EncodePrivateKey,EncodePublicKey},
};
use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

use super::random::{RANDOM,rng_error};
const SIGNATURE:&str="java/security/Signature";
const GENERATOR:&str="java/security/KeyPairGenerator";
const FACTORY:&str="java/security/KeyFactory";
const PAIR:&str="java/security/KeyPair";
const PRIVATE:&str="java/security/PrivateKey";
const PUBLIC:&str="java/security/PublicKey";
const EC_SPEC:&str="java/security/spec/ECGenParameterSpec";
const PUBLIC_SPEC:&str="java/security/spec/X509EncodedKeySpec";
const PRIVATE_SPEC:&str="java/security/spec/PKCS8EncodedKeySpec";
const SIGN_ERROR:&str="java/security/SignatureException";

pub(super) fn native(class:&str)->bool{
    matches!(class,RANDOM|SIGNATURE|GENERATOR|FACTORY|PAIR|PUBLIC|PRIVATE|EC_SPEC|PUBLIC_SPEC|PRIVATE_SPEC)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(PUBLIC,"java/security/interfaces/ECPublicKey"|"java/security/interfaces/ECKey")|(PRIVATE,"java/security/interfaces/ECPrivateKey"|"java/security/interfaces/ECKey"))||name==RANDOM&&target=="java/util/Random"||matches!(target,"java/security/Key"|"java/io/Serializable")&&matches!(name,PRIVATE|PUBLIC)
        ||target=="java/security/spec/AlgorithmParameterSpec"&&name==EC_SPEC
        ||matches!(target,"java/security/spec/EncodedKeySpec"|"java/security/spec/KeySpec")&&matches!(name,PRIVATE_SPEC|PUBLIC_SPEC)
}

fn invalid_key<E>(_:E)->Fault{Fault::new("java/security/InvalidKeyException","invalid EC key")}

impl Execution<'_>{
    fn key_pair(&mut self,public:Value,private:Value)->Result<Value>{
        let pair=self.new_object(PAIR)?;
        self.put(pair,"public",public)?;
        self.put(pair,"private",private)?;
        Ok(pair)
    }

    fn key_bytes(&self,key:Value,ty:&str)->Result<&[u8]>{
        if self.vm.heap.class(key)?!=ty{return Err(invalid_key(()));}
        self.bytes(key)
    }

    pub(super) fn signature(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (GENERATOR|FACTORY|SIGNATURE,"getInstance")=>{
                let algorithm=self.text(first()?)?.to_owned();
                let supported=match m.class{
                    SIGNATURE=>matches!(algorithm.to_ascii_uppercase().as_str(),"SHA256WITHECDSA"|"SHA256WITHECDSAINP1363FORMAT"),
                    _=>algorithm.eq_ignore_ascii_case("EC"),
                };
                if !supported||args.len()!=1{return Err(Fault::new("java/security/NoSuchAlgorithmException",algorithm));}
                let value=self.new_object(m.class)?;
                self.put(value,"algorithm",first()?)?;
                Ok(value)
            }
            (EC_SPEC,"<init>")=>self.put(this,"curve",first()?).map(|_|Null),
            (EC_SPEC,"getName")=>Ok(self.field(this,"curve")),
            (GENERATOR,"initialize")=>{
                let bits=match first()?{
                    Value::Int(n)=>n,
                    spec=>match self.text(self.field(spec,"curve"))?{
                        "secp256r1"|"prime256v1"|"1.2.840.10045.3.1.7"|"NIST P-256"=>256,
                        "secp384r1"|"1.3.132.0.34"|"NIST P-384"=>384,
                        _=>0
                    }
                };
                if args.len()!=1||!matches!(bits,256|384){return Err(Fault::new("java/security/InvalidAlgorithmParameterException","unsupported EC parameters"));}
                self.put(this,"bits",Value::Int(bits))?;
                Ok(Null)
            }
            (GENERATOR,"generateKeyPair"|"genKeyPair")=>{
                self.charge(100_000)?;
                let (private,public)=if self.field(this,"bits")==Value::Int(384){
                    let key=p384::ecdsa::SigningKey::try_generate().map_err(rng_error)?;
                    (key.to_pkcs8_der(),key.verifying_key().to_public_key_der())
                }else{
                    let key=SigningKey::try_generate().map_err(rng_error)?;
                    (key.to_pkcs8_der(),key.verifying_key().to_public_key_der())
                };
                let private=private.map_err(invalid_key)?;
                let public=public.map_err(invalid_key)?;
                let private=self.allocate(PRIVATE,Data::Bytes(private.as_bytes().to_vec()))?;
                let public=self.allocate(PUBLIC,Data::Bytes(public.as_bytes().to_vec()))?;
                self.key_pair(public,private)
            }
            (PAIR,"<init>")=>{
                self.put(this,"public",first()?)?;
                self.put(this,"private",arg(args,1)?)?;
                Ok(Null)
            }
            (PAIR,"getPublic")=>Ok(self.field(this,"public")),
            (PAIR,"getPrivate")=>Ok(self.field(this,"private")),
            (PUBLIC_SPEC|PRIVATE_SPEC,"<init>")=>{
                let bytes=self.bytes(first()?)?.to_owned();
                self.vm.heap.reserve(bytes.len())?;
                self.object_mut(this)?.data=Data::Bytes(bytes);
                Ok(Null)
            }
            (FACTORY,"generatePublic"|"generatePrivate")=>{
                let class=if m.name=="generatePrivate"{PRIVATE}else{PUBLIC};
                let spec=if class==PRIVATE{PRIVATE_SPEC}else{PUBLIC_SPEC};
                let bytes=self.key_bytes(first()?,spec)?;
                let valid=if class==PRIVATE{
                    SigningKey::from_pkcs8_der(bytes).is_ok()||p384::ecdsa::SigningKey::from_pkcs8_der(bytes).is_ok()
                }else{
                    VerifyingKey::from_public_key_der(bytes).is_ok()||p384::ecdsa::VerifyingKey::from_public_key_der(bytes).is_ok()
                };
                if !valid{return Err(invalid_key(()));}
                self.allocate(class,Data::Bytes(bytes.to_owned()))
            }
            (PUBLIC|PRIVATE|PUBLIC_SPEC|PRIVATE_SPEC,"getEncoded")=>self.allocate("[B",Data::Bytes(self.bytes(this)?.to_vec())),
            (PUBLIC|PUBLIC_SPEC,"getFormat")=>self.string("X.509"),
            (PRIVATE|PRIVATE_SPEC,"getFormat")=>self.string("PKCS#8"),
            (PRIVATE|PUBLIC,"getAlgorithm")=>self.string("EC"),
            (SIGNATURE|GENERATOR|FACTORY,"getAlgorithm")=>Ok(self.field(this,"algorithm")),
            (SIGNATURE,"initSign"|"initVerify")=>{
                self.key_bytes(first()?,if m.name=="initSign"{PRIVATE}else{PUBLIC})?;
                self.put(this,"key",first()?)?;
                self.object_mut(this)?.data=Data::Bytes(Vec::new());
                Ok(Null)
            }
            (SIGNATURE,"update")=>{
                if self.field(this,"key")==Null{return Err(Fault::new(SIGN_ERROR,"signature is uninitialized"));}
                let input=match first()?{Value::Int(b)=>vec![b as u8],_=>self.digest_slice(args)?.to_owned()};
                self.charge(input.len()/8)?;
                self.stream_write(this,&input)?;
                Ok(Null)
            }
            (SIGNATURE,"sign"|"verify") if m.name=="verify"||args.is_empty()=>{
                let key=self.field(this,"key");
                if key==Null{return Err(Fault::new(SIGN_ERROR,"signature is uninitialized"));}
                self.charge(100_000)?;
                let p1363=self.text(self.field(this,"algorithm"))?.eq_ignore_ascii_case("SHA256withECDSAinP1363Format");
                let input=std::mem::replace(&mut self.object_mut(this)?.data,Data::Bytes(Vec::new()));
                let Data::Bytes(input)=input else{return Err(Fault::new(SIGN_ERROR,"signature is uninitialized"));};
                if m.name=="sign"{
                    let signing=SigningKey::from_pkcs8_der(self.key_bytes(key,PRIVATE)?).map_err(invalid_key)?;
                    let signature:Signature=signing.try_sign(&input).map_err(|_|Fault::new(SIGN_ERROR,"signing failed"))?;
                    let bytes=if p1363{signature.to_bytes().to_vec()}else{signature.to_der().as_bytes().to_vec()};
                    self.allocate("[B",Data::Bytes(bytes))
                }else{
                    let verifying=VerifyingKey::from_public_key_der(self.key_bytes(key,PUBLIC)?).map_err(invalid_key)?;
                    let bytes=self.digest_slice(args)?;
                    let signature=if p1363{Signature::from_slice(bytes)}else{Signature::from_der(bytes)};
                    Ok(signature.is_ok_and(|sig|verifying.verify(&input,&sig).is_ok()).into())
                }
            }
            _=>return Ok(None),
        }?;
        Ok(Some(value))
    }
}
