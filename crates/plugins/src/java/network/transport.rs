use std::collections::HashMap;
use std::fs;
use std::io::{self,Read};
use calcite_http::artifacts::{self,Library};
use std::path::{Path,PathBuf};
use std::time::{Duration,Instant};

use ureq::http::{Request,Response,Uri,Method,HeaderMap};
use ureq::http::header::{HOST,CONTENT_LENGTH,CONNECTION,TRANSFER_ENCODING,UPGRADE,LOCATION};

pub(super) const LIMIT:usize=crate::archive::MAX_ENTRY;
pub(super) const TIMEOUT:Duration=Duration::from_secs(10);

pub(super) type Reply=std::result::Result<Response<Vec<u8>>,String>;

fn origin(uri:&Uri)->Option<String>{
    let scheme=uri.scheme_str()?;
    if !matches!(scheme,"http"|"https") {return None;}
    let authority=uri.authority()?.as_str();
    let host=uri.host()?;
    if host.is_empty() || !host.is_ascii() || authority.contains(['@','\\','%']) {return None;}
    let port=uri.port_u16().unwrap_or(if scheme=="https"{443}else{80});
    if authority!=host && authority!=format!("{host}:{port}") {return None;}
    Some(format!("{scheme}://{}:{port}",host.to_ascii_lowercase()))
}

struct Rule{
    host:String,
    origin:String,
    get_only:bool,
    resource:Option<String>,
}

impl Rule{
    fn parse(entry:String)->io::Result<Self>{
        let invalid=||io::Error::new(io::ErrorKind::InvalidData,"invalid network.yml entry, expected an HTTP origin or GET followed by an HTTP origin or URL");
        let get=entry.strip_prefix("GET ");
        let uri=get.unwrap_or(&entry).parse::<Uri>().map_err(|_|invalid())?;
        if entry.contains('#'){return Err(invalid());}
        let origin=origin(&uri).ok_or_else(invalid)?;
        let resource=if !matches!(uri.path(),""|"/")||uri.query().is_some(){
            if get.is_none(){return Err(invalid());}
            Some(uri.path_and_query().ok_or_else(invalid)?.as_str().to_owned())
        }else{None};
        Ok(Self{host:uri.host().ok_or_else(invalid)?.to_owned(),origin,get_only:get.is_some(),resource})
    }

    fn permits(&self,destination:&str,req:&Request<Vec<u8>>)->bool{
        self.origin==destination&&(!self.get_only||req.method()==Method::GET&&req.body().is_empty())&&
            self.resource.as_ref().is_none_or(|path|req.uri().path_and_query().is_some_and(|value|value.as_str()==path))
    }
}

#[derive(Default)]
pub(super) struct Policy{
    origins:HashMap<String,Vec<Rule>>,
    pub(super) open:bool,
    mirror:Option<PathBuf>,
}

impl Policy {
    pub(super) fn load(directory:&Path)->io::Result<Self>{
        let path=directory.join("network.yml");
        let mirror=Some(directory.join(".libraries"));
        let data=match fs::read_to_string(&path) {
            Ok(data)=>data,
            Err(e) if e.kind()==io::ErrorKind::NotFound && fs::symlink_metadata(&path).is_err_and(|e|e.kind()==io::ErrorKind::NotFound)=>return Ok(Self{open:true,mirror,..Self::default()}),
            Err(e)=>return Err(e),
        };
        Ok(Self{mirror,..Self::parse(&data)?})
    }

    pub(super) fn parse(data:&str)->io::Result<Self>{
        let entries:HashMap<String,Vec<String>>=serde_saphyr::from_str(data)
            .map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"network.yml must map each plugin name to a list of HTTP origins"))?;
        let mut origins=HashMap::new();
        for (name,list) in entries{
            origins.insert(name,list.into_iter().map(Rule::parse).collect::<io::Result<Vec<_>>>()?);
        }
        Ok(Self{origins,..Self::default()})
    }

    pub(super) fn permits_tls(&self, plugin: &str, name: &str, port: u16) -> bool {
        if self.open { return true; }
        let host = if name.contains(':') { format!("[{name}]") } else { name.to_owned() };
        let destination = format!("https://{}:{port}", host.to_ascii_lowercase());
        self.origins.get(plugin).is_some_and(|rules| {
            rules.iter().any(|rule| !rule.get_only && rule.origin == destination)
        })
    }

    pub(super) fn permits_lookup(&self, plugin: &str, name: &str) -> bool {
        self.open || self.origins.get(plugin).is_some_and(|rules| {
            rules.iter().any(|rule| rule.host.eq_ignore_ascii_case(name))
        })
    }

    pub(super) fn request(&self,plugin:&str,mut req:Request<Vec<u8>>,timeout:Duration,follow:bool)->Result<Outbound,String>{
        if req.body().len()>LIMIT || req.uri().to_string().len()>16_384 {return Err("request exceeds plugin limit".into());}
        let mut allowed=origin(req.uri()).ok_or("invalid HTTP destination")?;
        let mut permission=self.open;
        let mut redirect=self.open;
        let mut unrestricted=self.open;
        for rule in self.origins.get(plugin).into_iter().flatten().filter(|rule|rule.permits(&allowed,&req)){
            permission=true;
            redirect|=rule.resource.is_none();
            unrestricted|= !rule.get_only;
        }
        if permission&&!unrestricted{
            req.headers_mut().clear();
            req.headers_mut().insert("user-agent","Calcite".parse().map_err(|_|"invalid user agent")?);
        }
        let mut download=None;
        if req.method()==Method::GET && req.body().is_empty(){
            let url=req.uri().to_string();
            let (jar,checksum)=["sha1","md5","sha256","sha512"].into_iter().find_map(|algorithm|{
                let (jar,suffix)=url.rsplit_once('.')?;
                (suffix==algorithm).then_some((jar,Some(algorithm)))
            }).unwrap_or((&url,None));
            if let Some(library)=artifacts::maven_library(jar){
                let mirror=if let Some(root)=&self.mirror{
                    let path=crate::java::io::checked_path(root,&root.join(library.filename())).map_err(|_|"invalid local library path")?;
                    path.is_file().then(||root.clone())
                }else{None};
                *req.uri_mut()=library.url.parse().map_err(|_|"invalid library URL")?;
                allowed=origin(req.uri()).ok_or("invalid library origin")?;
                req.headers_mut().clear();
                download=Some(Download{library,mirror,checksum});
            }
        }
        if download.is_none() && !permission{
            if std::env::var_os("CALCITE_TRACE_JAR").is_some(){eprintln!("TRACE_HTTP {plugin} {} {allowed}{} query={} body={}",req.method(),req.uri().path(),req.uri().query().is_some(),req.body().len());}
            return Err(format!("{plugin} may not contact {allowed} under plugins/network.yml"));
        }
        if !matches!(*req.method(),Method::GET|Method::HEAD|Method::OPTIONS|Method::PUT|Method::POST|Method::PATCH|Method::DELETE) {
            return Err("unsupported HTTP method".into());
        }
        let mut total=0;
        for (name,v) in req.headers(){
            if matches!(*name,HOST|CONTENT_LENGTH|CONNECTION|TRANSFER_ENCODING|UPGRADE)||name.as_str().starts_with("proxy-"){
                return Err("restricted HTTP header".into());
            }
            total+=name.as_str().len()+v.as_bytes().len();
            if total>65_536 {return Err("HTTP headers exceed plugin limit".into());}
        }
        Ok(Outbound{req,timeout:timeout.min(TIMEOUT),follow:follow&&redirect&&download.is_none(),open:self.open,allowed,download})
    }
}

pub(super) struct Outbound {
    req:Request<Vec<u8>>,
    timeout:Duration,
    follow:bool,
    open:bool,
    allowed:String,
    download:Option<Download>,
}

struct Download {
    library:Library,
    mirror:Option<PathBuf>,
    checksum:Option<&'static str>,
}

impl Download{
    fn read(&self,root:&Path)->Reply{
        let name=self.library.filename();
        let path=crate::java::io::checked_path(root,&root.join(name)).map_err(|_|"invalid local library path")?;
        let mut bytes=Vec::new();
        fs::File::open(path).and_then(|f|f.take(LIMIT as u64+1).read_to_end(&mut bytes))
            .map_err(|_|"cannot read local library")?;
        self.response(bytes)
    }

    fn response(&self,mut bytes:Vec<u8>)->Reply{
        if bytes.len()>LIMIT||!artifacts::verify(bytes.as_slice(),self.library.digest).map_err(|e|e.to_string())?{
            return Err(format!("{} failed SHA-512 verification",self.library.name));
        }
        if let Some(algorithm)=self.checksum{
            let digest=crate::java::digest::bytes(algorithm,&bytes).map_err(|_|"invalid checksum type")?;
            bytes=crate::java::digest::hex(&digest).into_bytes();
        }
        Response::builder().header(CONTENT_LENGTH,bytes.len()).body(bytes).map_err(|_|"invalid library response".into())
    }
}

impl Outbound {
    pub(super) fn send(self)->Reply{
        self.send_bounded(crate::java::io::MAX_TRANSFER)
    }

    pub(super) fn send_connection(self)->Reply{
        let limit=if self.open&&self.req.method()==Method::GET{128<<20}else{crate::java::io::MAX_TRANSFER};
        self.send_bounded(limit)
    }

    fn send_bounded(mut self,max:usize)->Reply{
        if let Some(download)=&self.download&&let Some(root)=&download.mirror{return download.read(root);}
        let deadline=Instant::now()+self.timeout;
        for _ in 0..6 {
            let left=deadline.saturating_duration_since(Instant::now());
            if left.is_zero(){return Err("HTTP timeout".into());}
            let agent=calcite_http::direct(left);
            let (parts,body)=self.req.into_parts();
            let mut request=Request::builder().uri(parts.uri.clone()).method(parts.method.clone());
            *request.headers_mut().ok_or("invalid HTTP request")?=parts.headers.clone();
            let response=if body.is_empty() && matches!(parts.method,Method::GET|Method::HEAD) {
                agent.run(request.body(()).map_err(|_|"invalid HTTP request")?)
            }else{
                agent.run(request.body(body.as_slice()).map_err(|_|"invalid HTTP request")?)
            }.map_err(|_|format!("HTTP request to {} failed",self.allowed))?;
            if self.follow && matches!(response.status().as_u16(),301|302|303|307|308)
                && let Some(location)=response.headers().get(LOCATION).and_then(|v|v.to_str().ok()) {
                let next=crate::java::uri::resolve(&parts.uri.to_string(),location).map_err(|_|"invalid HTTP redirect")?;
                let next=next.parse::<Uri>().map_err(|_|"invalid HTTP redirect")?;
                let Some(destination)=origin(&next) else{return Err("invalid HTTP redirect".into())};
                if destination!=self.allowed{
                    if !self.open{return Err("cross-origin redirect blocked".into());}
                    self.allowed=destination;
                }
                let get=response.status().as_u16()==303 || matches!(response.status().as_u16(),301|302)&&parts.method==Method::POST;
                self.req=Request::from_parts(parts,body);
                if get { *self.req.method_mut()=Method::GET;self.req.body_mut().clear(); }
                *self.req.uri_mut()=next;
                continue;
            }
            let (parts,body)=response.into_parts();
            let limit=if self.download.is_some(){LIMIT}
                else if parts.status.is_success()&&parts.headers.get(CONTENT_LENGTH).and_then(|h|h.to_str().ok()?.parse::<usize>().ok()).is_some_and(|n|n<=max){max}
                else{crate::java::io::MAX_TRANSFER};
            let bytes=body.into_with_config().limit(limit as u64).read_to_vec()
                .map_err(|error|format!("cannot read HTTP response ({} MiB limit): {error}",limit>>20))?;
            if let Some(download)=&self.download{
                if !parts.status.is_success(){return Err(format!("{} returned HTTP {}",download.library.name,parts.status));}
                return download.response(bytes);
            }
            return Ok(Response::from_parts(parts,bytes));
        }
        Err("too many HTTP redirects".into())
    }
}

pub(super) fn request(method:&str,uri:&str,headers:HeaderMap,body:Vec<u8>)->Result<Request<Vec<u8>>,String>{
    let mut request=Request::builder().uri(uri).method(method).body(body).map_err(|_|"invalid HTTP request")?;
    *request.headers_mut()=headers;
    Ok(request)
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::{Read,Write};
    use std::net::{Ipv4Addr,TcpListener};

    fn outbound(policy:&Policy,plugin:&str,url:&str)->Result<Outbound,String>{
        policy.request(plugin,request("GET",url,HeaderMap::new(),Vec::new())?,Duration::from_secs(30),true)
    }

    #[test]
    fn lookup_permission_is_scoped_to_the_plugin_and_exact_host() {
        let policy = Policy::parse("Example: ['GET https://example.org:9443/status']").unwrap();
        assert!(policy.permits_lookup("Example", "EXAMPLE.ORG"));
        assert!(!policy.permits_lookup("Other", "example.org"));
        assert!(!policy.permits_lookup("Example", "example.org.invalid"));
        assert!(!policy.permits_lookup("Example", "sub.example.org"));
    }

    #[test]
    fn empty_policy_blocks_external_discovery_documents(){
        let policy=Policy::parse("{}").unwrap();
        for url in [
            "https://client.discovery.minecraft-services.net/api/v1.0/discovery/MinecraftPE/builds/1.0.0.0",
            "https://authorization.franchise.minecraft-services.net/.well-known/openid-configuration"
        ]{
            assert!(outbound(&policy,"Example",url).is_err());
        }
    }

    #[test]
    fn download_pins_do_not_allow_custom_headers_parameters_posts_or_redirects(){
        let policy=Policy::default();
        let url=calcite_http::artifacts::LIBRARIES.lines().next().unwrap().split_ascii_whitespace().nth(2).unwrap();
        let mut headers=HeaderMap::new();
        headers.insert("x-custom","not-forwarded".parse().unwrap());
        let req=request("GET",url,headers,Vec::new()).unwrap();
        let result=policy.request("Example",req,Duration::from_secs(30),true).unwrap();
        assert!(result.req.headers().is_empty());
        assert_eq!(result.timeout,TIMEOUT);
        assert!(!result.follow);
        assert!(result.download.is_some());
        for (method,body)in[("POST",Vec::new()),("HEAD",Vec::new()),("GET",vec![7])]{
            let req=request(method,url,HeaderMap::new(),body).unwrap();
            assert!(policy.request("Example",req,TIMEOUT,false).is_err());
        }
        for changed in [format!("{url}?q=1"),url.replace("https","http"),format!("{url}/more")]{
            assert!(outbound(&policy,"Example",&changed).is_err());
        }
        assert!(outbound(&Policy::parse("{}").unwrap(),"Example",url).unwrap().download.is_some());
    }

    #[test]
    fn missing_network_file_allows_any_destination_but_keeps_library_pins(){
        let directory=std::env::temp_dir().join(format!("calcite-network-{}",std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let policy=Policy::load(&directory).unwrap();
        let mut headers=HeaderMap::new();
        headers.insert("authorization","kept".parse().unwrap());
        let req=request("POST","https://api.example.org/v1",headers,vec![1]).unwrap();
        let result=policy.request("Example",req,TIMEOUT,true).unwrap();
        assert!(result.req.headers().contains_key("authorization"));
        assert!(result.follow&&result.download.is_none());
        let url=calcite_http::artifacts::LIBRARIES.lines().next().unwrap().split_ascii_whitespace().nth(2).unwrap();
        assert!(outbound(&policy,"Example",url).unwrap().download.is_some());
        fs::write(directory.join("network.yml"),"{}").unwrap();
        assert!(outbound(&Policy::load(&directory).unwrap(),"Example","https://api.example.org").is_err());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn get_only_routes_require_an_empty_body_and_reject_redirects_from_pinned_paths(){
        let policy=Policy::parse("Example: ['GET https://example.org/releases.json', 'GET https://other.test']").unwrap();
        let url="https://example.org/releases.json";
        let mut headers=HeaderMap::new();
        headers.insert("authorization","unused".parse().unwrap());
        let req=request("GET",url,headers,Vec::new()).unwrap();
        let result=policy.request("Example",req,TIMEOUT,true).unwrap();
        assert!(!result.req.headers().contains_key("authorization"));
        assert!(!result.follow);
        assert!(outbound(&policy,"Example","https://other.test/releases").unwrap().follow);
        assert!(outbound(&policy,"Example","https://example.org/releases.json?q=1").is_err());
        assert!(outbound(&policy,"Other",url).is_err());
        for (method,body) in [("GET",vec![1]),("POST",Vec::new()),("HEAD",Vec::new())]{
            let req=request(method,url,HeaderMap::new(),body).unwrap();
            assert!(policy.request("Example",req,TIMEOUT,false).is_err());
        }
    }

    #[test]
    fn permissions_are_per_plugin_scheme_host_and_port(){
        let policy=Policy::parse("Example: [https://example.org]").unwrap();
        let url="https://EXAMPLE.ORG:443/endpoint";
        assert!(outbound(&policy,"Example",url).is_ok());
        assert!(outbound(&policy,"Other",url).is_err());
        for value in ["http://example.org","https://example.org:8080","https://www.example.org",
            "https://example.org.invalid","https://domain@example.org","https://example.org%2f","ftp://example.org"]{
            assert!(outbound(&policy,"Example",value).is_err());
        }
        for header in ["host","content-length","transfer-encoding","connection","upgrade","proxy-authorization"]{
            let mut headers=HeaderMap::new();
            headers.insert(header,"blocked".parse().unwrap());
            let req=request("GET",url,headers,Vec::new()).unwrap();
            assert!(policy.request("Example",req,TIMEOUT,false).is_err());
        }
        for value in ["https://example.org/path","https://example.org?query","https://example.org#fragment","not-an-origin"]{
            assert!(Policy::parse(&format!("Example: [{value}]")).is_err());
        }
    }

    #[test]
    fn follows_local_redirect_and_rejects_origin_change(){
        let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
        let base=format!("http://{}",listener.local_addr().unwrap());
        let policy=Policy::parse(&format!("Example: [{base}]")).unwrap();
        let server=std::thread::spawn(move||{
            for (path,destination) in [("/first","/second"),("/second","https://example.invalid/third")]{
                let(mut stream,_)=listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut request=Vec::new();
                for byte in std::io::BufReader::new(&stream).bytes().take(4096){
                    request.push(byte.unwrap());
                    if request.ends_with(b"\r\n\r\n"){break;}
                }
                assert!(request.starts_with(format!("GET {path} ").as_bytes()));
                write!(stream,"HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: {destination}\r\nContent-Length: 0\r\n\r\n").unwrap();
            }
        });
        let result=outbound(&policy,"Example",&format!("{base}/first")).unwrap().send();
        assert_eq!(result.unwrap_err(),"cross-origin redirect blocked");
        server.join().unwrap();
    }
}
