use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use Value::Null;
use calcite_java_core::base64::{decode, encode};
use p384::{
    SecretKey,
    elliptic_curve::Generate,
    pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey},
};

pub(super) const SIGNALING: &str =
    "org/cloudburstmc/netty/channel/nethernet/signaling/NetherNetHTTPServerSignaling";
const IDENTITY: &str = "org/cloudburstmc/netty/util/nethernet/OperatorIdentity";
pub(crate) const DEFAULT_HEADERS: &str = "io/netty/handler/codec/http/DefaultHttpHeaders";
pub(crate) const HEADERS: &str = "io/netty/handler/codec/http/HttpHeaders";

fn key_error<E: std::fmt::Display>(e: E) -> Fault {
    Fault::new("java/security/GeneralSecurityException", e.to_string())
}

impl Execution<'_> {
    fn operator_identity(&mut self, file: Value, domain: Value, create: bool) -> Result<Value> {
        let path = self.file_path(file)?;
        let secret = if path.try_exists()? || !create {
            let pem = String::from_utf8(self.read_file(&path)?).map_err(key_error)?;
            let der = decode(
                &pem.lines()
                    .filter(|l| !l.starts_with("-----"))
                    .collect::<String>(),
            )
            .ok_or_else(|| key_error("invalid EC key PEM"))?;
            if pem.contains("BEGIN EC PRIVATE KEY") {
                SecretKey::from_sec1_der(&der).map_err(key_error)?
            } else {
                SecretKey::from_pkcs8_der(&der).map_err(key_error)?
            }
        } else {
            let secret = SecretKey::try_generate().map_err(key_error)?;
            let der = secret.to_pkcs8_der().map_err(key_error)?;
            let mut pem = String::from("-----BEGIN PRIVATE KEY-----\n");
            for part in der.as_bytes().chunks(48) {
                pem.push_str(&encode(part));
                pem.push('\n');
            }
            pem.push_str("-----END PRIVATE KEY-----\n");
            self.write_file(&path, pem.as_bytes())?;
            secret
        };
        self.new_operator(secret, domain)
    }

    fn new_operator(&mut self, secret: SecretKey, domain: Value) -> Result<Value> {
        let private = self.allocate(
            "java/security/PrivateKey",
            Data::Bytes(
                secret
                    .to_pkcs8_der()
                    .map_err(key_error)?
                    .as_bytes()
                    .to_vec(),
            ),
        )?;
        let public = self.allocate(
            "java/security/PublicKey",
            Data::Bytes(
                secret
                    .public_key()
                    .to_public_key_der()
                    .map_err(key_error)?
                    .as_bytes()
                    .to_vec(),
            ),
        )?;
        let value = self.new_object(IDENTITY)?;
        self.invoke(Member::new(IDENTITY,"<init>","(Ljava/security/PrivateKey;Ljava/security/PublicKey;Ljava/time/Instant;Ljava/lang/String;)V"),Some(value),&[private,public,Null,domain],true)?;
        Ok(value)
    }

    pub(crate) fn signaling_method(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(Some(match (m.class, m.name) {
            ("org/cloudburstmc/netty/util/nethernet/IdentityPublicKey", "canonical") => {
                let key = p384::PublicKey::from_public_key_der(self.bytes(arg(args, 0)?)?)
                    .map_err(key_error)?;
                self.allocate(
                    "[B",
                    Data::Bytes(
                        key.to_public_key_der()
                            .map_err(key_error)?
                            .as_bytes()
                            .to_vec(),
                    ),
                )?
            }
            (IDENTITY, "generate") => {
                self.new_operator(SecretKey::try_generate().map_err(key_error)?, arg(args, 0)?)?
            }
            (IDENTITY, "fromPemOrCreate" | "fromPem") => {
                self.operator_identity(arg(args, 0)?, arg(args, 1)?, m.name == "fromPemOrCreate")?
            }
            (DEFAULT_HEADERS, "<init>") => {
                self.object_mut(this)?.data = Data::Map(Vec::new());
                Null
            }
            (HEADERS | DEFAULT_HEADERS, "isEmpty")
                if matches!(self.object(this)?.data, Data::Map(_)) =>
            {
                self.pairs(this)?.is_empty().into()
            }
            (HEADERS | DEFAULT_HEADERS, "add" | "set")
                if args.len() == 2 && matches!(self.object(this)?.data, Data::Map(_)) =>
            {
                self.put(this, "requestHeaders", this)?;
                self.add_header(this, args[0], args[1], m.name == "set")?;
                this
            }
            (SIGNALING, "listen") => {
                if self.instance_field(
                    Member::new(SIGNALING, "sslContext", "Lio/netty/handler/ssl/SslContext;"),
                    this,
                    None,
                )? != Null
                {
                    return Err(Fault::new(
                        "java/net/ConnectException",
                        "TLS server context unsupported",
                    ));
                }
                self.listen_tcp(this, arg(args, 0)?, 128)?;
                self.vm
                    .network
                    .http
                    .running
                    .insert(this.index()?, self.principal);
                Null
            }
            (SIGNALING, "isActive") => self
                .vm
                .network
                .http
                .running
                .contains_key(&this.index()?)
                .into(),
            (SIGNALING, "close") => {
                let id = this.index()?;
                self.vm.network.http.running.remove(&id);
                self.vm.network.channels.listeners.remove(&id);
                return Ok(None);
            }
            _ => return Ok(None),
        }))
    }
}

impl Execution<'_> {
    pub(super) fn signal_request(
        &mut self,
        server: Value,
        remote: Value,
        host: &str,
        method: &str,
        uri: &str,
        body: &[u8],
    ) -> Result<Value> {
        const INFO: &str = "org/cloudburstmc/netty/channel/nethernet/signaling/ClientInfo";
        let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
        let args = self.allocate("java/util/LinkedHashMap", Data::Map(Vec::new()))?;
        let mut parameters = std::collections::BTreeMap::<String, Vec<Value>>::new();
        for part in query.split('&').take(64) {
            if let Some((key, value)) = part.split_once('=') {
                let key = percent_encoding::percent_decode_str(key)
                    .decode_utf8_lossy()
                    .into_owned();
                let value =
                    self.string(percent_encoding::percent_decode_str(value).decode_utf8_lossy())?;
                parameters.entry(key).or_default().push(value);
            }
        }
        for (key, values) in parameters {
            let key = self.string(key)?;
            let list = self.list(values)?;
            self.map_put(args, key, list)?;
        }
        let info = self.invoke(
            Member::new(INFO, "fromQuery", &format!("(Ljava/util/Map;)L{INFO};")),
            None,
            &[args],
            true,
        )?;
        let host = self.string(host)?;
        let empty = self.string("")?;
        let (future, code, mime) = if path == "/v1/join" && method == "GET" {
            let provider = self.instance_field(
                Member::new(
                    SIGNALING,
                    "motdProvider",
                    "Lorg/cloudburstmc/netty/channel/nethernet/signaling/MotdProvider;",
                ),
                server,
                None,
            )?;
            let pong=self.virtual_call(provider,"getMotd","(Ljava/lang/String;Ljava/net/InetSocketAddress;Lorg/cloudburstmc/netty/channel/nethernet/signaling/ClientInfo;)Lorg/cloudburstmc/netty/channel/nethernet/signaling/PongData;",&[host,remote,info])?;
            if pong == Null {
                return Ok(Null);
            }
            let json = self.virtual_call(pong, "toJson", "()Ljava/lang/String;", &[])?;
            (self.completed_future(json)?, 200, "application/json")
        } else if let Some(network) = path
            .strip_prefix("/v1/join/")
            .filter(|p| !p.is_empty() && !p.contains('/') && p.len() <= 256)
            && method == "POST"
        {
            let network = self.string(network)?;
            let Ok(sdp) = std::str::from_utf8(body) else {
                return Ok(Null);
            };
            let sdp = self.string(sdp)?;
            let answer=self.virtual_call(server,"acceptOffer","(Ljava/lang/String;Ljava/lang/String;Ljava/net/InetSocketAddress;Ljava/lang/String;Lorg/cloudburstmc/netty/channel/nethernet/signaling/ClientInfo;)Ljava/util/concurrent/CompletableFuture;",&[network,sdp,remote,host,info])?;
            (answer, 200, "application/sdp")
        } else if path == "/v1/join" || path.starts_with("/v1/join/") {
            (self.completed_future(empty)?, 405, "text/plain")
        } else {
            return Ok(Null);
        };
        let mut headers = format!("Content-Type: {mime}\r\n");
        let wrapper = self.instance_field(
            Member::new(
                SIGNALING,
                "responseHeaders",
                &format!("L{SIGNALING}$ResponseHeaders;"),
            ),
            server,
            None,
        )?;
        if wrapper != Null {
            let extra = self.instance_field(
                Member::new(
                    &format!("{SIGNALING}$ResponseHeaders"),
                    "headers",
                    "Lio/netty/handler/codec/http/HttpHeaders;",
                ),
                wrapper,
                None,
            )?;
            for (name, value) in self.network_headers(extra)?.iter() {
                headers.push_str(&format!(
                    "{name}: {}\r\n",
                    value.to_str().map_err(key_error)?
                ));
            }
        }
        let headers = self.string(headers)?;
        self.put(future, "httpHeaders", headers)?;
        self.put(future, "signal", true.into())?;
        self.put(future, "status", Value::Int(code))?;
        Ok(future)
    }
}
