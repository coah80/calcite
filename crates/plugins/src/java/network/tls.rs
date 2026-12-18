use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const KEY_STORE:&str="java/security/KeyStore";
const SECURITY:&str="java/security/Security";
const SERVICE:&str="java/security/Provider$Service";
const PROVIDER:&str="java/security/Provider";
const KEY_FACTORY:&str="javax/net/ssl/KeyManagerFactory";
const FACTORY:&str="javax/net/ssl/TrustManagerFactory";
pub(super) const TLS_SOCKET:&str="javax/net/ssl/SSLSocket";
const PARAMETERS:&str="javax/net/ssl/SSLParameters";
const PROTOCOLS:[&str;4]=["TLS","TLSv1.2","TLSv1.3","SSL"];
const CONTEXT:&str="javax/net/ssl/SSLContext";
const SECURE_SOCKETS:&str="javax/net/ssl/SSLSocketFactory";
const SOCKETS:&str="javax/net/SocketFactory";
const TRUST:&str="javax/net/ssl/TrustManager";
const X509:&str="javax/net/ssl/X509TrustManager";
const PLATFORM:&str="platform";
const UNSUPPORTED:&str="java/security/NoSuchAlgorithmException";

pub(in crate::java) fn native(name:&str)->bool{
    matches!(name,TLS_SOCKET|PARAMETERS|KEY_STORE|SECURITY|SERVICE|PROVIDER|KEY_FACTORY|FACTORY|CONTEXT|SECURE_SOCKETS|SOCKETS|TRUST|X509)
}

pub(in crate::java) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(TLS_SOCKET,super::socket::SOCKET)|(X509,TRUST)|(SECURE_SOCKETS,SOCKETS))
}

impl Execution<'_>{
    pub(in crate::java) fn tls_configuration(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (KEY_STORE,"getDefaultType")=>self.string("pkcs12")?,
            (SECURITY,"getProviders") if args.is_empty()=>{
                let provider=self.named(PROVIDER,"RustCrypto")?;
                self.allocate(m.result(),Data::Values(vec![provider]))?
            }
            (SECURITY,"getAlgorithms")|(PROVIDER,"getServices"|"getService")=>{
                let mut services=Vec::new();
                let algorithms=crate::java::random::RANDOM_ALGORITHMS.into_iter().map(|name|("SecureRandom",name))
                    .chain(crate::java::signature::SIGNATURES.into_iter().map(|name|("Signature",name)))
                    .chain(["SHA-1","SHA-224","SHA-256","SHA-384","SHA-512","MD5"].into_iter().map(|name|("MessageDigest",name)))
                    .chain(["HmacSHA256","HmacSHA384","HmacSHA512"].into_iter().map(|name|("Mac",name)))
                    .chain(["AES/GCM/NoPadding","AES/CTR/NoPadding","AES/CFB8/NoPadding"].into_iter().map(|name|("Cipher",name)))
                    .chain([("KeyManagerFactory","SunX509"),("TrustManagerFactory","PKIX"),
                        ("KeyAgreement","ECDH"),("KeyPairGenerator","EC"),("KeyFactory","EC"),("KeyFactory","RSA"),("AlgorithmParameters","EC"),("KeyGenerator","AES")])
                    .chain(PROTOCOLS.map(|name|("SSLContext",name)));
                for (kind,name) in algorithms{
                    if m.name=="getAlgorithms"{
                        if self.text(first()?).is_ok_and(|requested|requested.eq_ignore_ascii_case(kind)){
                            services.push(self.string(name.to_ascii_uppercase())?);
                        }
                        continue;
                    }
                    if m.name=="getService"&&(!self.text(first()?)?.eq_ignore_ascii_case(kind)||!self.text(arg(args,1)?)?.eq_ignore_ascii_case(name)){
                        continue;
                    }
                    let service=self.named(SERVICE,&format!("{kind}.{name}"))?;
                    self.put(service,"provider",this)?;
                    let kind=self.string(kind)?;
                    let name=self.string(name)?;
                    self.put(service,"type",kind)?;
                    self.put(service,"algorithm",name)?;
                    services.push(service);
                }
                if m.name=="getService"{services.first().copied().unwrap_or(Null)}else{self.set(services)?}
            }
            (SERVICE,"getType")=>self.field(this,"type"),
            (SERVICE,"getAlgorithm")=>self.field(this,"algorithm"),
            (SERVICE,"getProvider")=>self.field(this,"provider"),
            (PROVIDER,"getName")=>self.string(self.text(this)?.to_owned())?,
            (KEY_FACTORY,"getDefaultAlgorithm")=>self.string("SunX509")?,
            (KEY_FACTORY,"init") if first()?==Null=>{
                self.put(this,"ready",true.into())?;
                Null
            }
            (KEY_FACTORY,"getKeyManagers")=>{
                if !self.field(this,"ready").truth(){return Err(Fault::new("java/lang/IllegalStateException","key manager factory is uninitialized"));}
                self.allocate(m.result(),Data::Values(Vec::new()))?
            }
            (FACTORY,"getDefaultAlgorithm")=>self.string("PKIX")?,
            (KEY_FACTORY|FACTORY|CONTEXT,"getInstance")=>{
                let name=self.text(first()?)?.to_owned();
                if args.len()!=1||!(m.class==FACTORY&&name.eq_ignore_ascii_case("PKIX")
                    ||m.class==KEY_FACTORY&&name.eq_ignore_ascii_case("SunX509")
                    ||m.class==CONTEXT&&PROTOCOLS.iter().any(|protocol|name.eq_ignore_ascii_case(protocol))){
                    return Err(Fault::new(UNSUPPORTED,name));
                }
                self.allocate(m.class,Data::Text(name))?
            }
            (KEY_FACTORY|FACTORY,"getAlgorithm")|(CONTEXT,"getProtocol")=>self.string(self.text(this)?.to_owned())?,
            (FACTORY,"init")=>{
                if first()?!=Null{return Err(Fault::new("java/security/KeyStoreException","custom trust stores are unsupported"));}
                self.put(this,"ready",true.into())?;
                Null
            }
            (FACTORY,"getTrustManagers")=>{
                if !self.field(this,"ready").truth(){return Err(Fault::new("java/lang/IllegalStateException","trust manager factory is uninitialized"));}
                let manager=self.named(X509,PLATFORM)?;
                self.allocate(m.result(),Data::Values(vec![manager]))?
            }
            (X509,"getAcceptedIssuers")=>self.allocate(m.result(),Data::Values(Vec::new()))?,
            (X509,"checkClientTrusted"|"checkServerTrusted")=>return Err(Fault::new("java/security/cert/CertificateException","certificate validation requires the HTTPS transport")),
            (CONTEXT,"getDefault")=>{
                let context=self.named(CONTEXT,"TLS")?;
                self.put(context,"ready",true.into())?;
                context
            }
            (CONTEXT,"init")=>{
                let managers=arg(args,1)?;
                let platform=self.named(X509,PLATFORM)?;
                if first()?!=Null&&!self.vm.heap.values(first()?)?.is_empty()||arg(args,2)?!=Null||managers!=Null&&*self.vm.heap.values(managers)?!=[platform]{
                    return Err(Fault::new("java/security/KeyManagementException","only platform verification is supported"));
                }
                self.put(this,"ready",true.into())?;
                Null
            }
            (CONTEXT,"getSocketFactory")=>{
                if !self.field(this,"ready").truth(){return Err(Fault::new("java/lang/IllegalStateException","TLS context is uninitialized"));}
                self.named(SECURE_SOCKETS,&self.text(this)?.to_owned())?
            }
            (SECURE_SOCKETS|SOCKETS,"getDefault")=>self.named(m.class,"TLS")?,
            (SECURE_SOCKETS|SOCKETS,"createSocket")=>{
                let secure=self.vm.heap.class(this)?==SECURE_SOCKETS;
                let protocol=if secure{self.string(self.text(this)?.to_owned())?}else{Null};
                self.create_client(protocol,args)?
            }
            (PARAMETERS,"<init>") if args.is_empty()=>Null,
            (PARAMETERS,"getEndpointIdentificationAlgorithm")=>self.field(this,"endpoint"),
            (PARAMETERS,"setEndpointIdentificationAlgorithm")=>{
                self.put(this,"endpoint",first()?)?;
                Null
            }
            (TLS_SOCKET,"getSSLParameters")=>{
                let parameters=self.new_object(PARAMETERS)?;
                self.put(parameters,"endpoint",self.field(this,"endpoint"))?;
                parameters
            }
            (TLS_SOCKET,"setSSLParameters")=>{
                let algorithm=self.field(first()?,"endpoint");
                if algorithm!=Null&&!self.text(algorithm)?.eq_ignore_ascii_case("HTTPS")&&!self.text(algorithm)?.is_empty(){
                    return Err(Fault::new("java/lang/IllegalArgumentException","unsupported endpoint algorithm"));
                }
                self.put(this,"endpoint",algorithm)?;
                Null
            }
            (TLS_SOCKET,"startHandshake")=>{self.handshake(this)?;Null}
            (TLS_SOCKET,_)=>return self.socket_api(Member::new(super::socket::SOCKET,m.name,m.descriptor),this,args),
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

pub(super) fn session(protocol: &str, host: &str, roots: Option<rustls::RootCertStore>) -> Result<rustls::ClientConnection> {
    use rustls::{ClientConfig, ClientConnection, pki_types::ServerName, version};
    use rustls_platform_verifier::BuilderVerifierExt;
    let versions: &[&rustls::SupportedProtocolVersion] = if protocol.eq_ignore_ascii_case("TLSv1.2") {
        &[&version::TLS12]
    } else if protocol.eq_ignore_ascii_case("TLSv1.3") {
        &[&version::TLS13]
    } else {
        rustls::DEFAULT_VERSIONS
    };
    let error = |e: rustls::Error| Fault::new("javax/net/ssl/SSLHandshakeException",e.to_string());
    let builder = ClientConfig::builder_with_provider(calcite_http::provider())
        .with_protocol_versions(versions).map_err(error)?;
    let config = match roots {
        Some(roots) => builder.with_root_certificates(roots),
        None => builder.with_platform_verifier().map_err(error)?,
    }.with_no_client_auth();
    let name = ServerName::try_from(host.trim_matches(['[',']']).to_owned())
        .map_err(|_| Fault::new("javax/net/ssl/SSLException","invalid peer name"))?;
    ClientConnection::new(config.into(),name).map_err(error)
}
