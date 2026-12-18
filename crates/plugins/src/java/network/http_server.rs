use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Plugins, Server};
use Value::{Int, Null};
use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Instant;

const SERVER: &str = "com/sun/net/httpserver/HttpServer";
const CONTEXT: &str = "com/sun/net/httpserver/HttpContext";
const EXCHANGE: &str = "com/sun/net/httpserver/HttpExchange";
const HEADERS: &str = "com/sun/net/httpserver/Headers";
const HANDLER: &str = "com/sun/net/httpserver/HttpHandler";
const STATE: &str = "java/lang/IllegalStateException";
const MAX_CLIENTS: usize = 64;
const MAX_BODY: usize = 1024 * 1024;

pub(in crate::java) fn native(class: &str) -> bool {
    matches!(class, SERVER | CONTEXT | EXCHANGE | HEADERS | HANDLER)
}

#[derive(Default)]
pub(super) struct Servers {
    pub(super) running: HashMap<usize, usize>,
    clients: Vec<Client>,
}

struct Client {
    stream: TcpStream,
    server: Value,
    owner: usize,
    start: Instant,
    input: Vec<u8>,
    exchange: Value,
    reply: Vec<u8>,
    sent: usize,
}

impl Servers {
    pub(super) fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.clients.iter().map(|c| c.exchange));
    }

    pub(super) fn remove(&mut self, owner: usize) {
        self.running.retain(|_, id| *id != owner);
        self.clients.retain(|c| c.owner != owner);
    }
}

struct Request {
    method: String,
    path: String,
    headers: ureq::http::HeaderMap,
    body: Vec<u8>,
}

fn parse(bytes: &[u8]) -> io::Result<Option<Request>> {
    let invalid = || io::Error::from(ErrorKind::InvalidData);
    let mut fields = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut fields);
    let httparse::Status::Complete(end) = req.parse(bytes).map_err(|_| invalid())? else {
        if bytes.len() > 16384 {
            return Err(invalid());
        }
        return Ok(None);
    };
    if end > 16384 {
        return Err(invalid());
    }
    let mut headers = ureq::http::HeaderMap::new();
    for header in req.headers.iter() {
        let name =
            ureq::http::HeaderName::from_bytes(header.name.as_bytes()).map_err(|_| invalid())?;
        let value = ureq::http::HeaderValue::from_bytes(header.value).map_err(|_| invalid())?;
        headers.append(name, value);
    }
    if headers.contains_key("transfer-encoding")
        || headers.get_all("content-length").iter().count() > 1
    {
        return Err(invalid());
    }
    let len = headers
        .get("content-length")
        .map_or(Some(0), |v| v.to_str().ok()?.parse::<usize>().ok())
        .ok_or_else(invalid)?;
    if len > MAX_BODY {
        return Err(invalid());
    }
    let Some(body) = bytes.get(end..end + len) else {
        return Ok(None);
    };
    Ok(Some(Request {
        method: req.method.ok_or_else(invalid)?.into(),
        path: req.path.ok_or_else(invalid)?.into(),
        headers,
        body: body.to_vec(),
    }))
}

fn response(code: u16, headers: &str, body: &[u8]) -> Vec<u8> {
    let reason = ureq::http::StatusCode::from_u16(code)
        .ok()
        .and_then(|s| s.canonical_reason())
        .unwrap_or("");
    let mut out = format!(
        "HTTP/1.1 {code} {reason}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

impl Plugins {
    pub(super) fn poll_http_servers(&mut self, server: &mut dyn Server) {
        let network = &mut self.network;
        for (&id, &owner) in &network.http.running {
            let Some(listener) = network.channels.listeners.get(&id) else {
                continue;
            };
            for _ in 0..4 {
                if network.http.clients.len() >= MAX_CLIENTS {
                    break;
                }
                let Ok((stream, _)) = listener.socket.accept() else {
                    break;
                };
                if stream.set_nonblocking(true).is_err() {
                    continue;
                }
                network.http.clients.push(Client {
                    stream,
                    server: Value::Ref(id),
                    owner,
                    start: Instant::now(),
                    input: Vec::new(),
                    exchange: Null,
                    reply: Vec::new(),
                    sent: 0,
                });
            }
        }
        let scope = self.heap.scope();
        let clients = std::mem::take(&mut network.http.clients);
        for client in &clients {
            self.heap.retain(&[client.exchange]);
        }
        for mut client in clients {
            if client.start.elapsed() > super::TIMEOUT
                || !self
                    .network
                    .http
                    .running
                    .contains_key(&client.server.index().unwrap_or(usize::MAX))
            {
                continue;
            }
            if client.reply.is_empty() && client.exchange == Null {
                let mut bytes = [0; 8192];
                match client.stream.read(&mut bytes) {
                    Ok(0) => continue,
                    Ok(n) => client.input.extend_from_slice(&bytes[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        self.network.http.clients.push(client);
                        continue;
                    }
                    Err(_) => continue,
                }
                match parse(&client.input) {
                    Err(_) => client.reply = response(400, "", &[]),
                    Ok(None) => {}
                    Ok(Some(request)) => {
                        client.input = Vec::new();
                        match self.attempt_once(
                            Some(server),
                            client.owner,
                            "HTTP request",
                            |exec| exec.dispatch_http(&client, request),
                        ) {
                            Some(Null) => client.reply = response(404, "", &[]),
                            Some(exchange) => client.exchange = exchange,
                            None => client.reply = response(500, "", &[]),
                        }
                    }
                }
            }
            if client.exchange != Null && self.heap.field(client.exchange,"signal").truth(){
                if self.heap.field(client.exchange,"done").truth(){
                    client.reply=self.attempt_once(Some(server),client.owner,"signaling response",|exec|{
                        let future=client.exchange;
                        let error=exec.field(future,"error");
                        let result=exec.field(future,"result");
                        let (code,content)=if error!=Null{
                            (403,String::new())
                        }else{
                            (exec.field(future,"status").int()? as u16,exec.text(result)?.to_owned())
                        };
                        let headers=exec.text(exec.field(future,"httpHeaders"))?;
                        Ok(response(code,headers,content.as_bytes()))
                    }).unwrap_or_else(||response(500,"",&[]));
                    client.exchange=Null;
                }
            }else if client.exchange != Null && self.heap.field(client.exchange, "finished").truth() {
                client.reply = self
                    .attempt_once(Some(server), client.owner, "HTTP response", |exec| {
                        exec.encode_response(client.exchange)
                    })
                    .unwrap_or_else(|| response(500, "", &[]));
                client.exchange = Null;
            }
            if !client.reply.is_empty() {
                match client.stream.write(&client.reply[client.sent..]) {
                    Ok(0) => continue,
                    Ok(n) => client.sent += n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => continue,
                }
                if client.sent == client.reply.len() {
                    continue;
                }
            }
            self.network.http.clients.push(client);
        }
        self.heap.leave(scope);
    }
}

impl Execution<'_> {
    fn dispatch_http(&mut self, client: &Client, request: Request) -> Result<Value> {
        let server = client.server;
        let path = request.path.split('?').next().unwrap_or_default();
        if self.vm.heap.class(server)?==super::signaling::SIGNALING {
            let remote=self.socket_address(client.stream.peer_addr()?)?;
            let host=request.headers.get("host").and_then(|s|s.to_str().ok()).unwrap_or_default();
            return self.signal_request(server,remote,host,&request.method,&request.path,&request.body);
        }
        let contexts = self.field(server, "contexts");
        let mut selected = None;
        for &context in self.vm.heap.values(contexts)?.iter() {
            let prefix = self.text(context)?;
            if path.starts_with(prefix) && selected.is_none_or(|(len, _)| prefix.len() > len) {
                selected = Some((prefix.len(), context));
            }
        }
        let Some((_, context)) = selected else {
            return Ok(Null);
        };
        let exchange = self.new_object(EXCHANGE)?;
        let headers = self.response_headers(&request.headers)?;
        let headers = self.copy_object(headers, HEADERS)?;
        let output = self.allocate(HEADERS, Data::Map(Vec::new()))?;
        let uri = self.allocate("java/net/URI", Data::Text(request.path))?;
        let body = self.stream("java/io/ByteArrayInputStream", request.body)?;
        let response = self.stream("java/io/ByteArrayOutputStream", Vec::new())?;
        let remote = self.socket_address(client.stream.peer_addr()?)?;
        let method = self.string(request.method)?;
        for (name, value) in [
            ("HttpContext", context),
            ("RequestURI", uri),
            ("RequestHeaders", headers),
            ("ResponseHeaders", output),
            ("RequestMethod", method),
            ("RequestBody", body),
            ("ResponseBody", response),
            ("LocalAddress", self.field(server, "local")),
            ("RemoteAddress", remote),
            ("ResponseCode", Int(-1)),
        ] {
            self.put(exchange, name, value)?;
        }
        let executor = self.field(server, "executor");
        if executor == Null {
            self.run_http_handler(exchange)?;
        } else {
            self.virtual_call(executor, "execute", "(Ljava/lang/Runnable;)V", &[exchange])?;
        }
        Ok(exchange)
    }

    fn run_http_handler(&mut self, exchange: Value) -> Result<()> {
        let handler = self.field(self.field(exchange, "HttpContext"), "handler");
        let result = self.virtual_call(
            handler,
            "handle",
            "(Lcom/sun/net/httpserver/HttpExchange;)V",
            &[exchange],
        );
        if self.suspended.is_none() {
            self.put(exchange, "finished", true.into())?;
        }
        result.map(|_| ())
    }

    fn encode_response(&self, exchange: Value) -> Result<Vec<u8>> {
        let code = u16::try_from(self.field(exchange, "ResponseCode").int()?)
            .map_err(|_| Fault::new(super::IO, "missing HTTP response code"))?;
        let mut headers = String::new();
        for &(key, values) in self.pairs(self.field(exchange, "ResponseHeaders"))? {
            let key = self.text(key)?;
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "connection" | "content-length" | "transfer-encoding"
            ) {
                continue;
            }
            ureq::http::HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| Fault::new(super::IO, "invalid response header"))?;
            for &v in self.vm.heap.values(values)?.iter() {
                let value = self.text(v)?;
                ureq::http::HeaderValue::from_str(value)
                    .map_err(|_| Fault::new(super::IO, "invalid response header"))?;
                headers.push_str(&format!("{key}: {value}\r\n"));
                if headers.len() > 16384 {
                    return Err(Fault::new(super::IO, "response headers too large"));
                }
            }
        }
        let len = self.field(exchange, "length").long()?;
        let data = self.bytes(self.field(exchange, "ResponseBody"))?;
        if len > 0 && len as usize != data.len() {
            return Err(Fault::new(super::IO, "incorrect response body length"));
        }
        Ok(response(code, &headers, if len < 0 { &[] } else { data }))
    }

    pub(in crate::java) fn http_server_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let class = self.vm.heap.class(this).unwrap_or(m.class).to_owned();
        let server = match class.as_str() {
            SERVER => this,
            CONTEXT => self.field(this, "server"),
            EXCHANGE => self.field(self.field(this, "HttpContext"), "server"),
            _ => Null,
        };
        self.vm
            .network
            .channels
            .check_owner(server, self.principal)?;
        let value = match (class.as_str(), m.name) {
            (SERVER, "create") => {
                let server = self.new_object(SERVER)?;
                let contexts = self.list(Vec::new())?;
                self.put(server, "contexts", contexts)?;
                if !args.is_empty() && first()? != Null {
                    self.listen_tcp(server, first()?, arg(args, 1)?.int()?)?;
                }
                server
            }
            (SERVER, "bind") => {
                self.listen_tcp(this, first()?, arg(args, 1)?.int()?)?;
                Null
            }
            (SERVER, "getAddress") => self.field(this, "local"),
            (SERVER, "setExecutor") => {
                if self.vm.network.http.running.contains_key(&this.index()?) {
                    return Err(Fault::new(STATE, "server already started"));
                }
                self.put(this, "executor", first()?)?;
                Null
            }
            (SERVER, "getExecutor") => self.field(this, "executor"),
            (SERVER, "createContext") => {
                let path = self.text(first()?)?.to_owned();
                let contexts = self.field(this, "contexts");
                if !path.starts_with('/')
                    || self
                        .vm
                        .heap
                        .values(contexts)?
                        .iter()
                        .any(|&v| self.text(v).ok() == Some(&path))
                {
                    return Err(Fault::new(super::ILLEGAL, "invalid or duplicate context"));
                }
                let context = self.allocate(CONTEXT, Data::Text(path))?;
                self.put(context, "handler", args.get(1).copied().unwrap_or(Null))?;
                self.put(context, "server", this)?;
                self.add_element(contexts, context, false)?;
                context
            }
            (CONTEXT, "getPath") => self.string(self.text(this)?.to_owned())?,
            (CONTEXT, "getServer") => self.field(this, "server"),
            (CONTEXT, "getHandler") => self.field(this, "handler"),
            (CONTEXT, "setHandler") => {
                self.put(this, "handler", first()?)?;
                Null
            }
            (SERVER, "start") => {
                let id = this.index()?;
                if !self.vm.network.channels.listeners.contains_key(&id)
                    || self.vm.network.http.running.contains_key(&id)
                {
                    return Err(Fault::new(STATE, "server unbound or already started"));
                }
                self.vm.network.http.running.insert(id, self.principal);
                Null
            }
            (SERVER, "stop") => {
                let id = this.index()?;
                self.vm.network.http.running.remove(&id);
                self.vm.network.channels.listeners.remove(&id);
                self.vm.network.http.clients.retain(|c| c.server != this);
                Null
            }
            (EXCHANGE, "run") => {
                self.run_http_handler(this)?;
                Null
            }
            (
                EXCHANGE,
                "getRemoteAddress" | "getLocalAddress" | "getRequestURI" | "getRequestMethod"
                | "getHttpContext" | "getRequestHeaders" | "getResponseHeaders" | "getRequestBody"
                | "getResponseBody" | "getResponseCode",
            ) => self.field(this, &m.name[3..]),
            (EXCHANGE, "sendResponseHeaders") => {
                if self.field(this, "ResponseCode") != Int(-1) {
                    return Err(Fault::new(super::IO, "headers already sent"));
                }
                self.put(this, "ResponseCode", first()?)?;
                self.put(this, "length", arg(args, 1)?)?;
                Null
            }
            (EXCHANGE, "close") => {
                self.put(this, "finished", true.into())?;
                Null
            }
            (HEADERS, "getFirst" | "get") => {
                let values = self.response_header(this, first()?)?;
                if values == Null || m.name == "get" {
                    values
                } else {
                    self.vm
                        .heap
                        .values(values)?
                        .first()
                        .copied()
                        .unwrap_or(Null)
                }
            }
            (HEADERS, "set" | "add") => {
                let key = self.string(self.text(first()?)?.to_ascii_lowercase())?;
                let old = self.response_header(this, key)?;
                let value = arg(args, 1)?;
                if m.name == "add" && old != Null {
                    self.add_element(old, value, false)?;
                } else {
                    let list = self.list(vec![value])?;
                    self.map_put(this, key, list)?;
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
