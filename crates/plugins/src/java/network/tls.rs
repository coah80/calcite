use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use rustls_platform_verifier::Verifier;
use x509_cert::der::{Decode, Encode};
use x509_cert::ext::pkix::{SubjectAltName, name::GeneralName};

const CERT_FACTORY:&str="java/security/cert/CertificateFactory";
const KEY_STORE: &str = "java/security/KeyStore";
const SECURITY: &str = "java/security/Security";
const SERVICE: &str = "java/security/Provider$Service";
const PROVIDER: &str = "java/security/Provider";
const KEY_FACTORY: &str = "javax/net/ssl/KeyManagerFactory";
const FACTORY: &str = "javax/net/ssl/TrustManagerFactory";
pub(super) const TLS_SOCKET: &str = "javax/net/ssl/SSLSocket";
const PARAMETERS: &str = "javax/net/ssl/SSLParameters";
const COMPLETED:&str="javax/net/ssl/HandshakeCompletedEvent";
const SESSION: &str = "javax/net/ssl/SSLSession";
pub(in crate::java) const CERT: &str = "java/security/cert/Certificate";
pub(in crate::java) const X509_CERT: &str = "java/security/cert/X509Certificate";
pub(in crate::java) const PRINCIPAL: &str = "javax/security/auth/x500/X500Principal";
const PROTOCOLS: [&str; 4] = ["TLS", "TLSv1.2", "TLSv1.3", "SSL"];
const CONTEXT: &str = "javax/net/ssl/SSLContext";
const SECURE_SOCKETS: &str = "javax/net/ssl/SSLSocketFactory";
const SOCKETS: &str = "javax/net/SocketFactory";
const TRUST: &str = "javax/net/ssl/TrustManager";
const X509: &str = "javax/net/ssl/X509TrustManager";
const PLATFORM: &str = "platform";
const UNSUPPORTED: &str = "java/security/NoSuchAlgorithmException";

pub(in crate::java) fn native(name: &str) -> bool {
    matches!(
        name,
        TLS_SOCKET | COMPLETED | "javax/net/ssl/HandshakeCompletedListener"
            | PARAMETERS
            | SESSION
            | CERT
            | X509_CERT
            | CERT_FACTORY
            | PRINCIPAL
            | KEY_STORE
            | SECURITY
            | SERVICE
            | PROVIDER
            | KEY_FACTORY
            | FACTORY
            | CONTEXT
            | SECURE_SOCKETS
            | SOCKETS
            | TRUST
            | X509
    )
}

pub(in crate::java) fn value_identity(name: &str) -> bool {
    matches!(name, CERT | X509_CERT | PRINCIPAL)
}

pub(in crate::java) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (TLS_SOCKET, super::socket::SOCKET)
            | (X509, TRUST)
            | (SECURE_SOCKETS, SOCKETS)
            | (X509_CERT, CERT | "java/io/Serializable")
            | (CERT, "java/io/Serializable")
            | (PRINCIPAL, "java/security/Principal" | "java/io/Serializable")
    )
}

fn cipher_name(suite: rustls::CipherSuite) -> String {
    match suite {
        rustls::CipherSuite::TLS13_AES_256_GCM_SHA384 => "TLS_AES_256_GCM_SHA384",
        rustls::CipherSuite::TLS13_AES_128_GCM_SHA256 => "TLS_AES_128_GCM_SHA256",
        rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256 => "TLS_CHACHA20_POLY1305_SHA256",
        rustls::CipherSuite::TLS13_AES_128_CCM_SHA256 => "TLS_AES_128_CCM_SHA256",
        rustls::CipherSuite::TLS13_AES_128_CCM_8_SHA256 => "TLS_AES_128_CCM_8_SHA256",
        _ => suite.as_str().unwrap_or("TLS_NULL_WITH_NULL_NULL"),
    }
    .to_owned()
}

fn protocol_name(version: rustls::ProtocolVersion) -> &'static str {
    match version {
        rustls::ProtocolVersion::TLSv1_3 => "TLSv1.3",
        rustls::ProtocolVersion::TLSv1_2 => "TLSv1.2",
        rustls::ProtocolVersion::TLSv1_1 => "TLSv1.1",
        rustls::ProtocolVersion::TLSv1_0 => "TLSv1",
        _ => "NONE",
    }
}

pub(super) fn default_protocols(protocol: &str) -> Vec<String> {
    if protocol.eq_ignore_ascii_case("TLSv1.2") {
        vec!["TLSv1.2".to_owned()]
    } else if protocol.eq_ignore_ascii_case("TLSv1.3") {
        vec!["TLSv1.3".to_owned()]
    } else {
        vec!["TLSv1.3".to_owned(), "TLSv1.2".to_owned()]
    }
}

pub(super) fn supported_ciphers() -> Vec<String> {
    calcite_http::provider()
        .cipher_suites
        .iter()
        .map(|suite| cipher_name(suite.suite()))
        .collect()
}

pub(super) fn validate_server_name(host: &str) -> Result<()> {
    rustls::pki_types::ServerName::try_from(host.trim_matches(['[', ']']))
        .map(|_| ())
        .map_err(|_| Fault::new("javax/net/ssl/SSLException", "invalid peer name"))
}

fn validate_protocols(list: Vec<String>) -> Result<Vec<String>> {
    for protocol in &list {
        if protocol != "TLSv1.3" && protocol != "TLSv1.2" {
            return Err(Fault::new(super::ILLEGAL, format!("unsupported protocol: {protocol}")));
        }
    }
    Ok(list)
}

fn validate_ciphers(list: Vec<String>) -> Result<Vec<String>> {
    let supported = supported_ciphers();
    for cipher in &list {
        if cipher != "TLS_FALLBACK_SCSV" && !supported.iter().any(|item| item == cipher) {
            return Err(Fault::new(super::ILLEGAL, format!("unsupported cipher suite: {cipher}")));
        }
    }
    Ok(list)
}

fn verify_cert_signature(cert_der: &[u8], pub_der: &[u8]) -> Result<()> {
    let parsed = x509_cert::Certificate::from_der(cert_der)
        .map_err(|e| Fault::new("java/security/cert/CertificateException", e.to_string()))?;
    let tbs = parsed
        .tbs_certificate()
        .to_der()
        .map_err(|e| Fault::new("java/security/cert/CertificateException", e.to_string()))?;
    let oid = parsed.signature_algorithm().oid.to_string();
    let (rsa_mode, digest) = match oid.as_str() {
        "1.2.840.10045.4.3.2" => (false, "SHA256"),
        "1.2.840.10045.4.3.3" => (false, "SHA384"),
        "1.2.840.113549.1.1.11" => (true, "SHA256"),
        "1.2.840.113549.1.1.12" => (true, "SHA384"),
        "1.2.840.113549.1.1.13" => (true, "SHA512"),
        "1.2.840.113549.1.1.5" => (true, "SHA1"),
        _ => {
            return Err(Fault::new(
                "java/security/NoSuchAlgorithmException",
                format!("unsupported signature algorithm {oid}"),
            ));
        }
    };
    let valid = crate::java::signature::verify_signature(
        pub_der,
        digest,
        &tbs,
        parsed.signature().raw_bytes(),
        rsa_mode,
        false,
    )?;
    if !valid {
        return Err(Fault::new(
            "java/security/SignatureException",
            "certificate signature invalid",
        ));
    }
    Ok(())
}

fn jks_invalid() -> Fault {
    Fault::new("java/io/IOException", "invalid JKS truststore")
}

fn jks_u32(input: &mut &[u8]) -> Result<u32> {
    let (bytes, rest) = input.split_first_chunk::<4>().ok_or_else(jks_invalid)?;
    *input = rest;
    Ok(u32::from_be_bytes(*bytes))
}

fn jks_utf(input: &mut &[u8]) -> Result<String> {
    calcite_java_core::mutf8::read_prefixed(input).map_err(|_| jks_invalid())
}

impl Execution<'_> {
    fn jks_entries(&mut self, stream: Value, password: Value) -> Result<Vec<(Value, Value)>> {
        use sha1::{Digest, Sha1};
        use subtle::ConstantTimeEq;
        let data = self.remaining_bytes(stream)?;
        self.charge(data.len() / 8)?;
        let (body, checksum) = data.split_last_chunk::<20>().ok_or_else(jks_invalid)?;
        let mut input = body;
        if jks_u32(&mut input)? != 0xfeedfeed { return Err(jks_invalid()); }
        let version = jks_u32(&mut input)?;
        if !matches!(version, 1 | 2) { return Err(jks_invalid()); }
        if password != Value::Null {
            let mut digest = Sha1::new();
            for unit in self.vm.heap.values(password)?.iter() {
                digest.update((unit.int()? as u16).to_be_bytes());
            }
            digest.update(b"Mighty Aphrodite");
            digest.update(body);
            if !bool::from(digest.finalize().as_slice().ct_eq(checksum)) {
                return Err(Fault::new("java/io/IOException", "JKS integrity check failed"));
            }
        }
        let count = jks_u32(&mut input)?;
        let mut entries = std::collections::BTreeMap::new();
        for _ in 0..count {
            match jks_u32(&mut input)? {
                2 => {}
                1 => return Err(Fault::new("java/io/IOException", "private keys are not trust anchors")),
                _ => return Err(jks_invalid()),
            }
            let alias = jks_utf(&mut input)?.to_lowercase();
            input = input.get(8..).ok_or_else(jks_invalid)?;
            if version == 2 {
                let kind = jks_utf(&mut input)?;
                if !kind.eq_ignore_ascii_case("X.509") && !kind.eq_ignore_ascii_case("X509") {
                    return Err(Fault::new("java/security/cert/CertificateException", kind));
                }
            }
            let size = jks_u32(&mut input)? as usize;
            let der = input.split_off(..size).ok_or_else(jks_invalid)?;
            x509_cert::Certificate::from_der(der).map_err(|_| {
                Fault::new("java/security/cert/CertificateException", "invalid X.509 certificate")
            })?;
            entries.insert(alias, der);
        }
        if !input.is_empty() { return Err(jks_invalid()); }
        entries.into_iter().map(|(alias, der)| {
            Ok((self.string(alias)?, self.allocate(X509_CERT, Data::Bytes(der.to_vec()))?))
        }).collect()
    }
    fn secure_factory(&mut self, context: Value) -> Result<Value> {
        if !self.field(context, "ready").truth() {
            return Err(Fault::new("java/lang/IllegalStateException", "TLS context is uninitialized"));
        }
        let factory = self.allocate(SECURE_SOCKETS, Data::Text(self.text(context)?.to_owned()))?;
        self.put(factory, "manager", self.field(context, "manager"))?;
        Ok(factory)
    }

    fn string_array(&mut self, items: impl IntoIterator<Item = String>) -> Result<Value> {
        let mut values = Vec::new();
        for item in items {
            values.push(self.string(item)?);
        }
        self.allocate("[Ljava/lang/String;", Data::Values(values))
    }

    fn read_string_array(&self, array: Value) -> Result<Vec<String>> {
        if array == Value::Null {
            return Err(Fault::new(super::ILLEGAL, "null array"));
        }
        let mut values = Vec::new();
        for &item in self.vm.heap.values(array)?.iter() {
            values.push(self.text(item)?.to_owned());
        }
        Ok(values)
    }

    fn parse_cert(&self, this: Value) -> Result<x509_cert::Certificate> {
        x509_cert::Certificate::from_der(self.bytes(this)?)
            .map_err(|e| Fault::new("java/security/cert/CertificateEncodingException", e.to_string()))
    }

    fn subject_alt_names(&mut self, this: Value) -> Result<Value> {
        let parsed = self.parse_cert(this).map_err(|e| {
            Fault::new("java/security/cert/CertificateParsingException", e.message)
        })?;
        let extension = parsed
            .tbs_certificate()
            .get_extension::<SubjectAltName>()
            .map_err(|e| Fault::new("java/security/cert/CertificateParsingException", e.to_string()))?;
        let Some((_, SubjectAltName(names))) = extension else {
            return Ok(Value::Null);
        };
        let mut rows = Vec::new();
        for name in names {
            let (tag, value) = match name {
                GeneralName::Rfc822Name(s) => (1, s.as_str().to_owned()),
                GeneralName::DnsName(s) => (2, s.as_str().to_owned()),
                GeneralName::UniformResourceIdentifier(s) => (6, s.as_str().to_owned()),
                GeneralName::IpAddress(octets) => {
                    let bytes = octets.as_bytes();
                    if let Ok(ip) = <[u8; 4]>::try_from(bytes) {
                        (7, Ipv4Addr::from(ip).to_string())
                    } else if let Ok(ip) = <[u8; 16]>::try_from(bytes) {
                        (7, Ipv6Addr::from(ip).to_string())
                    } else {
                        continue;
                    }
                }
                GeneralName::RegisteredId(oid) => (8, oid.to_string()),
                _ => continue,
            };
            let tag = self.boxed("java/lang/Integer", Value::Int(tag))?;
            let value = self.string(value)?;
            rows.push(self.list(vec![tag, value])?);
        }
        if rows.is_empty() {
            Ok(Value::Null)
        } else {
            self.list(rows)
        }
    }

    pub(super) fn handshake_completed(&mut self,socket:Value)->Result<()>{
        if self.field(socket,"notified").truth(){return Ok(());}
        self.put(socket,"notified",true.into())?;
        let listeners=self.field(socket,"handshakeListeners");
        if listeners==Value::Null{return Ok(());}
        let listeners=self.vm.heap.values(listeners)?.into_owned();
        let event=self.new_object(COMPLETED)?;
        let session=self.build_session(socket)?;
        self.put(event,"socket",socket)?;
        self.put(event,"session",session)?;
        for listener in listeners{
            self.virtual_call(listener,"handshakeCompleted","(Ljavax/net/ssl/HandshakeCompletedEvent;)V",&[event])?;
        }
        Ok(())
    }

    fn build_session(&mut self, this: Value) -> Result<Value> {
        let remote = self.field(this, "remote");
        let session = self.new_object(SESSION)?;
        if remote == Value::Null {
            self.put(session, "valid", false.into())?;
            self.put(session, "port", Value::Int(-1))?;
            let proto = self.string("NONE")?;
            let cipher = self.string("TLS_NULL_WITH_NULL_NULL")?;
            self.put(session, "protocol", proto)?;
            self.put(session, "cipher", cipher)?;
            return Ok(session);
        }
        self.handshake(this)?;
        let peer_name = {
            let host = self.field(remote, "hostname");
            if host != Value::Null {
                self.text(host)?.to_owned()
            } else {
                let ip = self.field(self.field(remote, "host"), "ip");
                if ip != Value::Null {
                    self.text(ip)?.to_owned()
                } else {
                    String::new()
                }
            }
        };
        let peer_port = self.field(remote, "port");
        let (proto, cipher, cert_ders) = {
            let client = self.client(this)?;
            let tls = client.tls.as_ref().ok_or_else(|| {
                Fault::new("javax/net/ssl/SSLHandshakeException", "TLS session missing")
            })?;
            let proto = tls
                .protocol_version()
                .map(protocol_name)
                .unwrap_or("NONE");
            let cipher = tls
                .negotiated_cipher_suite()
                .map(|s| cipher_name(s.suite()))
                .unwrap_or_else(|| "TLS_NULL_WITH_NULL_NULL".to_owned());
            let certs = tls
                .peer_certificates()
                .map(|list| list.iter().map(|c| c.as_ref().to_vec()).collect::<Vec<_>>())
                .unwrap_or_default();
            (proto, cipher, certs)
        };
        let proto = self.string(proto)?;
        let cipher = self.string(cipher)?;
        let peer_host = self.string(peer_name)?;
        let mut cert_values = Vec::with_capacity(cert_ders.len());
        for der in cert_ders {
            cert_values.push(self.allocate(X509_CERT, Data::Bytes(der))?);
        }
        let certs = self.allocate("[Ljava/security/cert/Certificate;", Data::Values(cert_values))?;
        self.put(session, "protocol", proto)?;
        self.put(session, "cipher", cipher)?;
        self.put(session, "host", peer_host)?;
        self.put(session, "port", peer_port)?;
        self.put(session, "certs", certs)?;
        self.put(session, "valid", true.into())?;
        Ok(session)
    }

    pub(in crate::java) fn tls_configuration(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (CERT_FACTORY,"getInstance")=>{
                let kind=self.text(first()?)?;
                if !kind.eq_ignore_ascii_case("X.509")&&!kind.eq_ignore_ascii_case("X509"){
                    return Err(Fault::new("java/security/cert/CertificateException",kind.to_owned()));
                }
                self.named(CERT_FACTORY,"X.509")?
            }
            (CERT_FACTORY,"getType")=>self.string("X.509")?,
            (CERT_FACTORY,"generateCertificate")=>{
                use rustls::pki_types::{CertificateDer,pem::PemObject};
                let bytes=self.remaining_bytes(first()?)?;
                let invalid=||Fault::new("java/security/cert/CertificateException","invalid X.509 certificate");
                let der=if bytes.first()==Some(&0x30){bytes}else{
                    CertificateDer::from_pem_slice(&bytes).map_err(|_|invalid())?.as_ref().to_vec()
                };
                x509_cert::Certificate::from_der(&der).map_err(|_|invalid())?;
                self.allocate(X509_CERT,Data::Bytes(der))?
            }
            (KEY_STORE, "getInstance")=>{
                let kind=self.text(first()?)?.to_owned();
                if !matches!(kind.to_ascii_lowercase().as_str(),"jks"|"pkcs12"|"jceks"){
                    return Err(Fault::new("java/security/KeyStoreException",kind));
                }
                let store=self.allocate(KEY_STORE,Data::Map(Vec::new()))?;
                self.put(store,"type",first()?)?;
                store
            }
            (KEY_STORE,"getType")=>self.field(this,"type"),
            (KEY_STORE,"load")=>{
                let entries = if first()? == Null { Vec::new() } else {
                    self.jks_entries(first()?, arg(args, 1)?)?
                };
                self.object_mut(this)?.data = Data::Map(entries);
                self.put(this,"ready",true.into())?;
                Null
            }
            (KEY_STORE,"aliases"|"size"|"getCertificate"|"setCertificateEntry"|"containsAlias"|"deleteEntry"|"isCertificateEntry")=>{
                if !self.field(this,"ready").truth(){return Err(Fault::new("java/security/KeyStoreException","uninitialized keystore"));}
                match m.name{
                    "aliases"=>self.enumeration(self.pairs(this)?.iter().map(|p|p.0).collect())?,
                    "size"=>Value::Int(self.pairs(this)?.len() as i32),
                    _=>{
                        let alias=self.string(self.text(first()?)?.to_lowercase())?;
                        let index=self.collection_index(this,alias)?;
                        match m.name{
                            "getCertificate"=>if let Some(i)=index{self.pairs(this)?[i].1}else{Null},
                            "setCertificateEntry"=>{
                                let cert=arg(args,1)?;
                                if cert==Null{return Err(Fault::null());}
                                self.map_put(this,alias,cert)?;
                                Null
                            }
                            "deleteEntry"=>{if let Some(i)=index{self.pairs_mut(this)?.remove(i);}Null}
                            _=>index.is_some().into()
                        }
                    }
                }
            }
            (KEY_STORE, "getDefaultType") => self.string("pkcs12")?,
            (SECURITY, "getProperty" | "setProperty") => {
                let properties = self.named(SECURITY, &self.principal.to_string())?;
                let key = self.text(first()?)?.to_owned();
                let value = self.field(properties, &key);
                if m.name == "setProperty" {
                    let new = arg(args, 1)?;
                    if key.len() > 512 || self.text(new)?.len() > 8192
                        || value == Null && self.object(properties)?.fields.len() >= 1024
                    {
                        return Err(Fault::invalid("security property limit exceeded"));
                    }
                    self.put(properties, &key, new)?;
                    Null
                } else if value != Null {
                    self.string(self.text(value)?.trim().to_owned())?
                } else {
                    match key.as_str() {
                        "ssl.TrustManagerFactory.algorithm" => self.string("PKIX")?,
                        "ssl.KeyManagerFactory.algorithm" => self.string("SunX509")?,
                        "keystore.type" => self.string("pkcs12")?,
                        _ => Null,
                    }
                }
            }
            (SECURITY, "getProviders") if args.is_empty() => {
                let provider = self.named(PROVIDER, "RustCrypto")?;
                if !matches!(self.object(provider)?.data,Data::Map(_)){
                    let name=self.string("RustCrypto")?;
                    let key=self.string("Provider.id name")?;
                    self.object_mut(provider)?.data=Data::Map(vec![(key,name)]);
                    self.put(provider,"Name",name)?;
                }
                self.allocate(m.result(), Data::Values(vec![provider]))?
            }
            (SECURITY, "getAlgorithms") | (PROVIDER, "getServices" | "getService") => {
                let mut services = Vec::new();
                let algorithms = crate::java::random::RANDOM_ALGORITHMS
                    .into_iter()
                    .map(|name| ("SecureRandom", name))
                    .chain(
                        crate::java::signature::SIGNATURES
                            .into_iter()
                            .map(|name| ("Signature", name)),
                    )
                    .chain(
                        ["SHA-1", "SHA-224", "SHA-256", "SHA-384", "SHA-512", "MD5"]
                            .into_iter()
                            .map(|name| ("MessageDigest", name)),
                    )
                    .chain(
                        ["HmacSHA256", "HmacSHA384", "HmacSHA512"]
                            .into_iter()
                            .map(|name| ("Mac", name)),
                    )
                    .chain(
                        ["AES/GCM/NoPadding", "AES/CTR/NoPadding", "AES/CFB8/NoPadding"]
                            .into_iter()
                            .map(|name| ("Cipher", name)),
                    )
                    .chain([
                        ("KeyManagerFactory", "SunX509"),
                        ("TrustManagerFactory", "PKIX"),
                        ("KeyAgreement", "ECDH"),
                        ("KeyPairGenerator", "EC"),
                        ("KeyFactory", "EC"),
                        ("KeyFactory", "RSA"),
                        ("AlgorithmParameters", "EC"),
                        ("KeyGenerator", "AES"),
                    ])
                    .chain(PROTOCOLS.map(|name| ("SSLContext", name)));
                for (kind, name) in algorithms {
                    if m.name == "getAlgorithms" {
                        if self
                            .text(first()?)
                            .is_ok_and(|requested| requested.eq_ignore_ascii_case(kind))
                        {
                            services.push(self.string(name.to_ascii_uppercase())?);
                        }
                        continue;
                    }
                    if m.name == "getService"
                        && (!self.text(first()?)?.eq_ignore_ascii_case(kind)
                            || !self.text(arg(args, 1)?)?.eq_ignore_ascii_case(name))
                    {
                        continue;
                    }
                    let service = self.named(SERVICE, &format!("{kind}.{name}"))?;
                    self.put(service, "provider", this)?;
                    let kind = self.string(kind)?;
                    let name = self.string(name)?;
                    self.put(service, "type", kind)?;
                    self.put(service, "algorithm", name)?;
                    services.push(service);
                }
                if m.name == "getService" {
                    services.first().copied().unwrap_or(Null)
                } else {
                    self.set(services)?
                }
            }
            (SERVICE, "getType") => self.field(this, "type"),
            (SERVICE, "getAlgorithm") => self.field(this, "algorithm"),
            (SERVICE, "getProvider") => self.field(this, "provider"),
            (PROVIDER, "getName") => self.field(this,"Name"),
            (KEY_FACTORY, "getDefaultAlgorithm") => self.string("SunX509")?,
            (KEY_FACTORY, "init") if first()? == Null => {
                self.put(this, "ready", true.into())?;
                Null
            }
            (KEY_FACTORY, "getKeyManagers") => {
                if !self.field(this, "ready").truth() {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "key manager factory is uninitialized",
                    ));
                }
                self.allocate(m.result(), Data::Values(Vec::new()))?
            }
            (FACTORY, "getDefaultAlgorithm") => self.string("PKIX")?,
            (KEY_FACTORY | FACTORY | CONTEXT, "getInstance") => {
                let name = self.text(first()?)?.to_owned();
                let valid_provider = if let Some(&provider) = args.get(1) {
                    provider == Null || self.text(provider)? == "RustCrypto"
                } else {
                    true
                };
                if (args.len() != 1 && (m.class != CONTEXT || args.len() != 2 || !valid_provider))
                    || !(m.class == FACTORY && name.eq_ignore_ascii_case("PKIX")
                        || m.class == KEY_FACTORY && name.eq_ignore_ascii_case("SunX509")
                        || m.class == CONTEXT
                            && PROTOCOLS
                                .iter()
                                .any(|protocol| name.eq_ignore_ascii_case(protocol)))
                {
                    return Err(Fault::new(UNSUPPORTED, name));
                }
                self.allocate(m.class, Data::Text(name))?
            }
            (KEY_FACTORY | FACTORY, "getAlgorithm") | (CONTEXT, "getProtocol") => {
                self.string(self.text(this)?.to_owned())?
            }
            (FACTORY, "init") => {
                let store = first()?;
                let manager = if store == Null {
                    self.named(X509, PLATFORM)?
                } else {
                    if !self.field(store, "ready").truth() {
                        return Err(Fault::new("java/security/KeyStoreException", "uninitialized keystore"));
                    }
                    let certs: Vec<_> = self.pairs(store)?.iter().map(|entry| entry.1).collect();
                    let mut roots = Vec::with_capacity(certs.len());
                    for &cert in &certs {
                        if self.vm.heap.class(cert)? != X509_CERT {
                            return Err(Fault::new("java/security/KeyStoreException", "expected X.509 certificate"));
                        }
                        roots.push(rustls::pki_types::CertificateDer::from(self.bytes(cert)?.to_vec()));
                    }
                    let verifier = Verifier::new_with_extra_roots(roots, calcite_http::provider())
                        .map_err(|e| Fault::new("java/security/KeyStoreException", e.to_string()))?;
                    let issuers = self.allocate("[Ljava/security/cert/X509Certificate;", Data::Values(certs))?;
                    let manager = self.allocate(X509, Data::TlsVerifier(Arc::new(verifier)))?;
                    self.put(manager, "issuers", issuers)?;
                    manager
                };
                self.put(this, "manager", manager)?;
                self.put(this, "ready", true.into())?;
                Null
            }
            (FACTORY, "getTrustManagers") => {
                if !self.field(this, "ready").truth() {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "trust manager factory is uninitialized",
                    ));
                }
                self.allocate(m.result(), Data::Values(vec![self.field(this, "manager")]))?
            }
            (X509, "getAcceptedIssuers") => {
                let issuers = self.field(this, "issuers");
                let certs = if issuers == Null { Vec::new() } else { self.vm.heap.values(issuers)?.into_owned() };
                self.allocate(m.result(), Data::Values(certs))?
            }
            (X509, "checkClientTrusted" | "checkServerTrusted") => {
                return Err(Fault::new(
                    "java/security/cert/CertificateException",
                    "certificate validation requires the HTTPS transport",
                ));
            }
            (CONTEXT,"setDefault")=>{
                let context=first()?;
                if context==Null{return Err(Fault::null());}
                let state=self.named(CONTEXT,&self.principal.to_string())?;
                self.put(state,"default",context)?;
                Null
            }
            (CONTEXT, "getDefault") => {
                let state=self.named(CONTEXT,&self.principal.to_string())?;
                let configured=self.field(state,"default");
                if configured!=Null{return Ok(Some(configured));}
                let context = self.allocate(CONTEXT, Data::Text("TLS".into()))?;
                self.put(context, "ready", true.into())?;
                self.put(state, "default", context)?;
                context
            }
            (CONTEXT, "init") => {
                let managers = arg(args, 1)?;
                let unsupported = || Fault::new("java/security/KeyManagementException", "unsupported TLS manager");
                if first()? != Null && !self.vm.heap.values(first()?)?.is_empty() || arg(args, 2)? != Null {
                    return Err(unsupported());
                }
                let manager = if managers == Null {
                    Null
                } else {
                    let platform = self.named(X509, PLATFORM)?;
                    let values = self.vm.heap.values(managers)?;
                    for &value in values.iter() {
                        if value != platform && (value == Null || !matches!(self.object(value)?.data, Data::TlsVerifier(_))) {
                            return Err(unsupported());
                        }
                    }
                    values.first().copied().unwrap_or(Null)
                };
                self.put(this, "manager", manager)?;
                self.put(this, "ready", true.into())?;
                Null
            }
            (CONTEXT, "getSocketFactory") => self.secure_factory(this)?,
            (SECURE_SOCKETS, "getDefault") => {
                let state = self.named(CONTEXT, &self.principal.to_string())?;
                let context = self.field(state, "default");
                if context == Null { self.named(SECURE_SOCKETS, "TLS")? } else { self.secure_factory(context)? }
            }
            (SOCKETS, "getDefault") => self.named(SOCKETS, "TLS")?,
            (SECURE_SOCKETS | SOCKETS, "createSocket") => {
                let secure = self.vm.heap.class(this)? == SECURE_SOCKETS;
                let protocol = if secure {
                    self.string(self.text(this)?.to_owned())?
                } else {
                    Null
                };
                let socket = self.create_client(protocol, args)?;
                let manager = self.field(this, "manager");
                if manager != Null && let Data::TlsVerifier(verifier) = &self.object(manager)?.data {
                    let verifier = verifier.clone();
                    self.client(socket)?.verifier = Some(verifier);
                }
                socket
            }
            (PARAMETERS, "<init>") if args.is_empty() => Null,
            (PARAMETERS, "getEndpointIdentificationAlgorithm") => self.field(this, "endpoint"),
            (PARAMETERS, "setEndpointIdentificationAlgorithm") => {
                self.put(this, "endpoint", first()?)?;
                Null
            }
            (PARAMETERS, "getApplicationProtocols") => {
                let existing = self.field(this, "alpn");
                if existing == Null {
                    self.string_array(std::iter::empty())?
                } else {
                    existing
                }
            }
            (PARAMETERS, "setApplicationProtocols") => {
                let list = self.read_string_array(first()?)?;
                let copy = self.string_array(list)?;
                self.put(this, "alpn", copy)?;
                Null
            }
            (PARAMETERS, "getProtocols") => self.field(this, "protocols"),
            (PARAMETERS, "setProtocols") => {
                let value = first()?;
                if value == Null {
                    self.put(this, "protocols", Null)?;
                } else {
                    let list = self.read_string_array(value)?;
                    let copy = self.string_array(list)?;
                    self.put(this, "protocols", copy)?;
                }
                Null
            }
            (PARAMETERS, "getCipherSuites") => self.field(this, "ciphers"),
            (PARAMETERS, "setCipherSuites") => {
                let value = first()?;
                if value == Null {
                    self.put(this, "ciphers", Null)?;
                } else {
                    let list = self.read_string_array(value)?;
                    let copy = self.string_array(list)?;
                    self.put(this, "ciphers", copy)?;
                }
                Null
            }
            (COMPLETED,"getSocket"|"getSource")=>self.field(this,"socket"),
            (COMPLETED,"getSession")=>self.field(this,"session"),
            (COMPLETED,"getCipherSuite"|"getPeerCertificates"|"getPeerPrincipal"|"getLocalCertificates"|"getLocalPrincipal")=>self.virtual_call(self.field(this,"session"),m.name,m.descriptor,args)?,
            (TLS_SOCKET,"addHandshakeCompletedListener"|"removeHandshakeCompletedListener")=>{
                let listener=arg(args,0)?;
                if listener==Null{return Err(Fault::new(super::ILLEGAL,"null handshake listener"));}
                let mut listeners=self.field(this,"handshakeListeners");
                if listeners==Null{
                    listeners=self.set(Vec::new())?;
                    self.put(this,"handshakeListeners",listeners)?;
                }
                if m.name.starts_with("add"){self.add_element(listeners,listener,true)?;}
                else if !self.virtual_call(listeners,"remove","(Ljava/lang/Object;)Z",&[listener])?.truth(){
                    return Err(Fault::new(super::ILLEGAL,"listener not registered"));
                }
                Null
            }
            (TLS_SOCKET,"getUseClientMode")=>true.into(),
            (TLS_SOCKET,"setUseClientMode")=>{
                if !arg(args,0)?.truth(){return Err(Fault::new("java/lang/UnsupportedOperationException","server TLS sockets are unsupported"));}
                Null
            }
            (TLS_SOCKET, "getSupportedProtocols") => {
                self.string_array(["TLSv1.3".to_owned(), "TLSv1.2".to_owned()])?
            }
            (TLS_SOCKET, "getEnabledProtocols") => {
                let items = self.client(this)?.tls_protocols.clone();
                self.string_array(items)?
            }
            (TLS_SOCKET, "setEnabledProtocols") => {
                let protocols = validate_protocols(self.read_string_array(first()?)?)?;
                self.client(this)?.tls_protocols = protocols;
                Null
            }
            (TLS_SOCKET, "getSupportedCipherSuites") => self.string_array(supported_ciphers())?,
            (TLS_SOCKET, "getEnabledCipherSuites") => {
                let items = self.client(this)?.tls_ciphers.clone();
                self.string_array(items)?
            }
            (TLS_SOCKET, "setEnabledCipherSuites") => {
                let ciphers = validate_ciphers(self.read_string_array(first()?)?)?;
                self.client(this)?.tls_ciphers = ciphers;
                Null
            }
            (TLS_SOCKET, "getSSLParameters") => {
                let (protocols, ciphers, alpn) = {
                    let client = self.client(this)?;
                    let alpn = client
                        .tls_alpn
                        .iter()
                        .filter_map(|item| std::str::from_utf8(item).ok().map(str::to_owned))
                        .collect::<Vec<_>>();
                    (
                        client.tls_protocols.clone(),
                        client.tls_ciphers.clone(),
                        alpn,
                    )
                };
                let parameters = self.new_object(PARAMETERS)?;
                self.put(parameters, "endpoint", self.field(this, "endpoint"))?;
                let protocols = self.string_array(protocols)?;
                let ciphers = self.string_array(ciphers)?;
                let alpn = self.string_array(alpn)?;
                self.put(parameters, "protocols", protocols)?;
                self.put(parameters, "ciphers", ciphers)?;
                self.put(parameters, "alpn", alpn)?;
                parameters
            }
            (TLS_SOCKET, "setSSLParameters") => {
                let params = first()?;
                if params == Null {
                    return Err(Fault::new(super::ILLEGAL, "null parameters"));
                }
                let algorithm = self.field(params, "endpoint");
                if algorithm != Null
                    && !self.text(algorithm)?.eq_ignore_ascii_case("HTTPS")
                    && !self.text(algorithm)?.is_empty()
                {
                    return Err(Fault::new(
                        super::ILLEGAL,
                        "unsupported endpoint algorithm",
                    ));
                }
                let protocols = self.field(params, "protocols");
                let parsed_protocols = if protocols != Null {
                    Some(validate_protocols(self.read_string_array(protocols)?)?)
                } else {
                    None
                };
                let ciphers = self.field(params, "ciphers");
                let parsed_ciphers = if ciphers != Null {
                    Some(validate_ciphers(self.read_string_array(ciphers)?)?)
                } else {
                    None
                };
                let alpn = self.field(params, "alpn");
                let parsed_alpn = if alpn != Null {
                    Some(
                        self.read_string_array(alpn)?
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .map(|s| s.into_bytes())
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                };
                self.put(this, "endpoint", algorithm)?;
                let client = self.client(this)?;
                if let Some(p) = parsed_protocols {
                    client.tls_protocols = p;
                }
                if let Some(c) = parsed_ciphers {
                    client.tls_ciphers = c;
                }
                if let Some(a) = parsed_alpn {
                    client.tls_alpn = a;
                }
                Null
            }
            (TLS_SOCKET, "getApplicationProtocol") => {
                let protocol = self
                    .client(this)?
                    .tls
                    .as_ref()
                    .and_then(|tls| tls.alpn_protocol())
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                    .unwrap_or("")
                    .to_owned();
                self.string(protocol)?
            }
            (TLS_SOCKET, "getSession") => self.build_session(this)?,
            (TLS_SOCKET, "startHandshake") => {
                self.handshake(this)?;
                Null
            }
            (TLS_SOCKET, _) => {
                return self.socket_api(
                    Member::new(super::socket::SOCKET, m.name, m.descriptor),
                    this,
                    args,
                );
            }
            (SESSION, "getProtocol") => self.field(this, "protocol"),
            (SESSION, "getCipherSuite") => self.field(this, "cipher"),
            (SESSION, "getPeerHost") => self.field(this, "host"),
            (SESSION, "getPeerPort") => self.field(this, "port"),
            (SESSION, "isValid") => self.field(this, "valid"),
            (SESSION, "getLocalCertificates"|"getLocalPrincipal") => Null,
            (SESSION, "getId") => self.allocate("[B", Data::Bytes(Vec::new()))?,
            (SESSION, "getPeerCertificates") => {
                let certs = self.field(this, "certs");
                if certs == Null || self.vm.heap.values(certs)?.is_empty() {
                    return Err(Fault::new(
                        "javax/net/ssl/SSLPeerUnverifiedException",
                        "peer not authenticated",
                    ));
                }
                let cloned = self.vm.heap.values(certs)?.to_vec();
                self.allocate("[Ljava/security/cert/Certificate;", Data::Values(cloned))?
            }
            (CERT | X509_CERT, "getType") => self.string("X.509")?,
            (CERT | X509_CERT, "getEncoded") => {
                self.allocate("[B", Data::Bytes(self.bytes(this)?.to_vec()))?
            }
            (CERT | X509_CERT, "getPublicKey") => {
                let parsed = self.parse_cert(this)?;
                let der = parsed
                    .tbs_certificate()
                    .subject_public_key_info()
                    .to_der()
                    .map_err(|e| {
                        Fault::new("java/security/cert/CertificateEncodingException", e.to_string())
                    })?;
                let class = if <rsa::PublicKey as rsa::pkcs8::DecodePublicKey>::from_public_key_der(&der).is_ok() {
                    "java/security/interfaces/RSAPublicKey"
                } else {
                    "java/security/PublicKey"
                };
                self.allocate(class, Data::Bytes(der))?
            }
            (CERT | X509_CERT, "verify") => {
                let key = first()?;
                let pub_der = self.bytes(key)?.to_vec();
                let cert_der = self.bytes(this)?.to_vec();
                verify_cert_signature(&cert_der, &pub_der)?;
                Null
            }
            (CERT | X509_CERT, "equals") => {
                let other = first()?;
                let same = other != Null
                    && matches!(self.vm.heap.class(other)?, CERT | X509_CERT)
                    && self.bytes(other)? == self.bytes(this)?;
                same.into()
            }
            (CERT | X509_CERT, "hashCode") => {
                let hash = self
                    .bytes(this)?
                    .iter()
                    .fold(1i32, |h, &b| h.wrapping_mul(31).wrapping_add(i32::from(b as i8)));
                Int(hash)
            }
            (X509_CERT, "getSubjectAlternativeNames") => self.subject_alt_names(this)?,
            (X509_CERT, "getSubjectX500Principal" | "getSubjectDN") => {
                let name = self.parse_cert(this)?.tbs_certificate().subject().to_string();
                self.named(PRINCIPAL, &name)?
            }
            (X509_CERT, "getIssuerX500Principal" | "getIssuerDN") => {
                let name = self.parse_cert(this)?.tbs_certificate().issuer().to_string();
                self.named(PRINCIPAL, &name)?
            }
            (PRINCIPAL, "<init>") => {
                let text = self.text(first()?)?.to_owned();
                self.object_mut(this)?.data = Data::Text(text);
                Null
            }
            (PRINCIPAL, "getName" | "toString") => self.string(self.text(this)?.to_owned())?,
            (PRINCIPAL, "equals") => {
                let other = first()?;
                let same = other != Null
                    && self.vm.heap.class(other)? == PRINCIPAL
                    && self.text(other)? == self.text(this)?;
                same.into()
            }
            (PRINCIPAL, "hashCode") => Int(calcite_java_core::string_hash(self.text(this)?)),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

pub(super) fn session(
    protocols: &[String],
    ciphers: &[String],
    alpn: &[Vec<u8>],
    host: &str,
    verifier: Option<Arc<Verifier>>,
) -> Result<rustls::ClientConnection> {
    use rustls::{ClientConfig, ClientConnection, ProtocolVersion, pki_types::ServerName, version};
    use rustls_platform_verifier::BuilderVerifierExt;
    let error = |e: rustls::Error| Fault::new("javax/net/ssl/SSLHandshakeException", e.to_string());
    let base = calcite_http::provider();
    let mut crypto = (*base).clone();
    if !ciphers.is_empty() {
        let mut chosen = Vec::new();
        for name in ciphers {
            if let Some(found) = base
                .cipher_suites
                .iter()
                .find(|suite| cipher_name(suite.suite()) == *name)
                && !chosen.iter().any(|existing: &rustls::SupportedCipherSuite| existing.suite() == found.suite())
            {
                chosen.push(*found);
            }
        }
        if chosen.is_empty() {
            return Err(Fault::new(
                "javax/net/ssl/SSLHandshakeException",
                "no supported cipher suites",
            ));
        }
        crypto.cipher_suites = chosen;
    }
    let has_v13 = crypto
        .cipher_suites
        .iter()
        .any(|s| s.version().version == ProtocolVersion::TLSv1_3);
    let has_v12 = crypto
        .cipher_suites
        .iter()
        .any(|s| s.version().version == ProtocolVersion::TLSv1_2);
    let want_v13 = protocols.is_empty() || protocols.iter().any(|p| p == "TLSv1.3");
    let want_v12 = protocols.is_empty() || protocols.iter().any(|p| p == "TLSv1.2");
    let mut versions: Vec<&'static rustls::SupportedProtocolVersion> = Vec::new();
    if want_v13 && has_v13 {
        versions.push(&version::TLS13);
    }
    if want_v12 && has_v12 {
        versions.push(&version::TLS12);
    }
    if versions.is_empty() {
        return Err(Fault::new(
            "javax/net/ssl/SSLHandshakeException",
            "no compatible TLS protocol and cipher suite",
        ));
    }
    let builder = ClientConfig::builder_with_provider(crypto.into())
        .with_protocol_versions(&versions)
        .map_err(error)?;
    let mut config = match verifier {
        Some(verifier) => builder.dangerous().with_custom_certificate_verifier(verifier),
        None => builder.with_platform_verifier().map_err(error)?,
    }
    .with_no_client_auth();
    if !alpn.is_empty() {
        config.alpn_protocols = alpn.to_vec();
    }
    let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned())
        .map_err(|_| Fault::new("javax/net/ssl/SSLException", "invalid peer name"))?;
    ClientConnection::new(config.into(), name).map_err(error)
}
