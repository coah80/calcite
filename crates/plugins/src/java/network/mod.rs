pub(super) mod socket;
pub(crate) mod datagram;
pub(super) mod cookies;
mod transport;
pub(super) mod client;
mod connection;
mod address;
pub(super) mod channels;
pub(super) mod http_server;
pub(super) mod tls;
mod webrtc;
pub(crate) mod signaling;

use std::path::Path;
use std::sync::mpsc::{self,Receiver,TryRecvError};
use std::time::Duration;

use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Result, Value};
use crate::{Log,Plugins,Server};

use transport::{Outbound,Policy,Reply,TIMEOUT};
use ureq::http::{HeaderMap, HeaderName, HeaderValue};

const HTTP:&str="java/net/http/HttpClient";
const REQUEST:&str="java/net/http/HttpRequest";
const RESPONSE:&str="java/net/http/HttpResponse";
const HEADERS:&str="java/net/http/HttpHeaders";
const IO:&str="java/io/IOException";
const ILLEGAL:&str="java/lang/IllegalArgumentException";
const OPTIONAL:&str="java/util/Optional";
const RUNNING:usize=4;
const QUEUED:usize=64;

struct Pending {
    owner:usize,
    future:Value,
    request:Value,
    handler:Value,
    outbound:Option<Outbound>,
    receive:Option<Receiver<Reply>>,
}

pub(crate) struct Network {
    policy:Policy,
    channels:channels::Channels,
    http:http_server::Servers,
    rtc:webrtc::Runtime,
    clients:std::collections::HashMap<usize, socket::Client>,
    pending:Vec<Pending>,
    datagrams:std::collections::HashMap<usize, datagram::Bound>,
}

impl Network{
    pub(crate) fn new(directory:&Path,log:fn(Log,&str))->Self{
        let policy=Policy::load(directory).unwrap_or_else(|e|{
            log(Log::Error,&format!("Plugin network disabled: {e}"));
            Policy::default()
        });
        Self{policy,rtc:Default::default(),channels:Default::default(),http:Default::default(),clients:Default::default(),pending:Vec::new(),datagrams:Default::default()}
    }

    pub(crate) fn roots(&self,roots:&mut Vec<Value>){
        self.channels.roots(roots);
        self.http.roots(roots);
        self.rtc.roots(roots);
        roots.extend(self.clients.keys().copied().map(Value::Ref));
        roots.extend(self.datagrams.keys().copied().map(Value::Ref));
        for task in &self.pending {roots.extend([task.future,task.request,task.handler]);}
    }

    fn launch(&mut self){
        let mut running=self.pending.iter().filter(|task|task.receive.is_some()).count();
        for task in &mut self.pending{
            if running>=RUNNING{break;}
            let Some(outbound)=task.outbound.take() else{continue};
            let (tx,receive)=mpsc::sync_channel(1);
            let _=std::thread::Builder::new().name("Plugin HTTP".to_owned()).spawn(move||{
                let _=tx.send(outbound.send());
            });
            task.receive=Some(receive);
            running+=1;
        }
    }

    pub(crate) fn remove(&mut self,owner:usize){
        self.pending.retain(|task|task.owner!=owner);
        self.launch();
        self.channels.remove(owner);
        self.http.remove(owner);
        self.rtc.remove(owner);
        self.clients.retain(|_,client|client.owner!=owner);
        self.datagrams.retain(|_,bound|bound.owner!=owner);
    }
}

impl Plugins{
    pub(crate) fn finish_requests(&mut self,server:&mut dyn Server){
        self.poll_http_servers(server);
        self.poll_webrtc(server);
        let mut complete=Vec::new();
        let mut index=0;
        while let Some(task)=self.network.pending.get(index){
            let reply=match task.receive.as_ref().map(Receiver::try_recv){
                Some(Ok(reply))=>reply,
                Some(Err(TryRecvError::Disconnected))=>Err("HTTP worker stopped".into()),
                Some(Err(TryRecvError::Empty))|None=>{index+=1;continue;}
            };
            complete.push((self.network.pending.remove(index),reply));
        }
        self.network.launch();
        let scope=self.heap.scope();
        for (task,_) in &complete{self.heap.retain(&[task.future,task.request,task.handler]);}
        for (task,reply) in complete{
            if !self.plugins[task.owner].enabled {continue;}
            self.attempt(Some(server),task.owner,"HTTP response",|exec|{
                if !exec.field(task.future,"done").truth(){
                    exec.complete_http(task.future,task.request,task.handler,reply)?;
                }
                Ok(())
            });
        }
        self.heap.leave(scope);
    }
}

impl Execution<'_>{
    fn network_headers(&self,request:Value)->Result<HeaderMap>{
        let mut headers=HeaderMap::new();
        let pairs=self.field(request,"requestHeaders");
        if pairs==Value::Null{return Ok(headers);}
        for &(key,value) in self.pairs(pairs)?{
            let name=HeaderName::from_bytes(self.text(key)?.as_bytes()).map_err(|_|Fault::new(ILLEGAL,"invalid header name"))?;
            for &item in self.vm.heap.values(value)?.iter(){
                let value=HeaderValue::from_str(self.text(item)?).map_err(|_|Fault::new(ILLEGAL,"invalid header value"))?;
                headers.try_append(name.clone(),value).map_err(|_|Fault::new(ILLEGAL,"too many headers"))?;
            }
        }
        Ok(headers)
    }

    fn add_header(&mut self,request:Value,key:Value,value:Value,replace:bool)->Result<()> {
        use Value::Null;
        let name=self.text(key)?.to_ascii_lowercase();
        if HeaderName::from_bytes(name.as_bytes()).is_err()||HeaderValue::from_str(self.text(value)?).is_err(){
            return Err(Fault::new(ILLEGAL,"invalid HTTP header"));
        }
        let mut map=self.field(request,"requestHeaders");
        if map==Null {
            map=self.empty_collection("Ljava/util/Map;")?;
            self.put(request,"requestHeaders",map)?;
        }
        let key=self.string(name)?;
        let previous=self.pairs(map)?.iter().find(|(k,_)|self.equal(*k,key)).map(|p|p.1);
        if !replace && let Some(list)=previous {
            self.vm.heap.reserve(size_of::<Value>())?;
            self.vm.heap.values_mut(list)?.push(value);
        }else{
            let list=self.list(vec![value])?;
            self.map_put(map,key,list)?;
        }
        Ok(())
    }

    fn response_headers(&mut self,headers:&HeaderMap)->Result<Value>{
        let map=self.empty_collection("Ljava/util/Map;")?;
        for key in headers.keys(){
            let name=self.string(key.as_str())?;
            let values=headers.get_all(key).iter().map(|v|self.string(String::from_utf8_lossy(v.as_bytes()).into_owned())).collect::<Result<_>>()?;
            let list=self.list(values)?;
            self.put(list,"immutable",true.into())?;
            self.map_put(map,name,list)?;
        }
        self.put(map,"immutable",true.into())?;
        Ok(map)
    }

    fn response_header(&mut self,map:Value,name:Value)->Result<Value>{
        let key=self.text(name)?;
        Ok(self.pairs(map)?.iter().find(|(k,_)|self.text(*k).is_ok_and(|s|s.eq_ignore_ascii_case(key))).map_or(Value::Null,|p|p.1))
    }

    pub(in crate::java) fn download_library(&mut self,url:&str)->Result<Option<Vec<u8>>>{
        self.charge(32768)?;
        let req=transport::request("GET",url,HeaderMap::new(),Vec::new()).map_err(|s|Fault::new(ILLEGAL,s))?;
        let plugin=&self.vm.plugins[self.principal].policy_name;
        let response=self.vm.network.policy.request(plugin,req,TIMEOUT,false).and_then(Outbound::send).map_err(|s|Fault::new(IO,s))?;
        match response.status().as_u16(){
            200=>Ok(Some(response.into_body())),
            404=>Ok(None),
            code=>Err(Fault::new(IO,format!("fetching {url} returned HTTP {code}")))
        }
    }

    fn outbound(&mut self,request:Value,timeout:Duration,follow:bool)->Result<Outbound>{
        let method=self.text(self.field(request,"method")).unwrap_or("GET");
        let uri=self.text(self.field(request,"uri"))?;
        let headers=self.network_headers(request)?;
        let body=self.field(request,"body");
        let body=if body==Value::Null{Vec::new()}else{self.bytes(body)?.to_vec()};
        let req=transport::request(method,uri,headers,body).map_err(|s|Fault::new(ILLEGAL,s))?;
        let plugin=&self.vm.plugins[self.principal].policy_name;
        self.vm.network.policy.request(plugin,req,timeout,follow).map_err(|s|Fault::new(IO,s))
    }

    fn complete_http(&mut self,future:Value,request:Value,handler:Value,reply:Reply)->Result<()> {
        let response=self.http_response(request,handler,reply);
        let (value,error)=match response{
            Ok(response)=>(response,Value::Null),
            Err(e) if e.class.is_empty()=>return Err(e),
            Err(e)=>(Value::Null,self.allocate(&e.class,Data::Text(e.message))?)
        };
        self.finish_future(future,value,error)?;
        Ok(())
    }

    fn send_async(&mut self,request:Value,handler:Value,outbound:Result<Outbound>)->Result<Value>{
        let future=self.future()?;
        match outbound{
            Err(fault)=>self.complete_http(future,request,handler,Err(fault.message))?,
            Ok(_) if self.vm.network.pending.len()>=RUNNING+QUEUED=>
                self.complete_http(future,request,handler,Err("too many queued plugin requests".into()))?,
            Ok(outbound)=>{
                self.vm.network.pending.push(Pending{owner:self.principal,request,future,handler,outbound:Some(outbound),receive:None});
                self.vm.network.launch();
            }
        }
        Ok(future)
    }
}
