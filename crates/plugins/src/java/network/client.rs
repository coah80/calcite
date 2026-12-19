use super::{HTTP,REQUEST,RESPONSE,HEADERS,IO,ILLEGAL,OPTIONAL,TIMEOUT,Reply,arg};
use crate::java::charset::{encode,decode};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use std::time::Duration;

const CLIENT_BUILDER:&str="java/net/http/HttpClient$Builder";
const REQUEST_BUILDER:&str="java/net/http/HttpRequest$Builder";
const PUBLISHERS:&str="java/net/http/HttpRequest$BodyPublishers";
const INFO:&str="java/net/http/HttpResponse$ResponseInfo";
pub(in crate::java) const SUBSCRIPTION:&str="java/util/concurrent/Flow$Subscription";
const HANDLERS:&str="java/net/http/HttpResponse$BodyHandlers";
const REDIRECT:&str="java/net/http/HttpClient$Redirect";
const VERSION:&str="java/net/http/HttpClient$Version";

impl Execution<'_>{
    fn save_http_body(&mut self,handler:Value,bytes:&[u8])->Result<Value>{
        use std::io::Write;
        let file=self.field(handler,"path");
        let path=self.private_path(self.principal,&self.file_path(file)?)?;
        let mut options=std::fs::OpenOptions::new();
        let append=self.field(handler,"APPEND").truth();
        let truncate=self.field(handler,"TRUNCATE_EXISTING").truth();
        options.write(true).append(append).truncate(truncate)
            .create(self.field(handler,"CREATE").truth()).create_new(self.field(handler,"CREATE_NEW").truth());
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options,0o600);
        let offset=if append{path.metadata().map_or(0,|meta|meta.len())}else{0};
        if offset.saturating_add(bytes.len() as u64)>crate::java::io::MAX_TRANSFER as u64{
            return Err(Fault::new(IO,"plugin file exceeds 64 MiB"));
        }
        self.charge_write(bytes.len())?;
        let mut output=options.open(path)?;
        output.write_all(bytes)?;
        if self.field(handler,"SYNC").truth(){output.sync_all()?;}
        else if self.field(handler,"DSYNC").truth(){output.sync_data()?;}
        Ok(file)
    }

    fn subscribed_body(&mut self,handler:Value,status:Value,headers:Value,bytes:Vec<u8>)->Result<Value>{
        let info=self.new_object(INFO)?;
        self.put(info,"statusCode",status)?;
        self.put(info,"headers",headers)?;
        let subscriber=self.virtual_call(handler,"apply","(Ljava/net/http/HttpResponse$ResponseInfo;)Ljava/net/http/HttpResponse$BodySubscriber;",&[info])?;
        if self.vm.heap.class(subscriber)?=="java/net/http/HttpResponse$BodySubscriber"&&self.text(subscriber).ok()==Some("ofInputStream"){
            return self.allocate("java/io/ByteArrayInputStream",Data::Bytes(bytes));
        }
        let subscription=self.new_object(SUBSCRIPTION)?;
        self.virtual_call(subscriber,"onSubscribe","(Ljava/util/concurrent/Flow$Subscription;)V",&[subscription])?;
        let body=self.virtual_call(subscriber,"getBody","()Ljava/util/concurrent/CompletionStage;",&[])?;
        for chunk in bytes.chunks(16384){
            if self.field(subscription,"cancelled").truth(){break;}
            let demand=self.field(subscription,"demand").long().unwrap_or_default();
            if demand==0{return Err(Fault::new(IO,"HTTP subscriber requested no data"));}
            self.put(subscription,"demand",Value::Long(demand-1))?;
            let len=chunk.len() as i32;
            let array=self.allocate("[B",Data::Bytes(chunk.to_vec()))?;
            let buffer=self.new_buffer("java/nio/ByteBuffer",array,0,len,len)?;
            let list=self.list(vec![buffer])?;
            self.virtual_call(subscriber,"onNext","(Ljava/lang/Object;)V",&[list])?;
        }
        if !self.field(subscription,"cancelled").truth(){self.virtual_call(subscriber,"onComplete","()V",&[])?;}
        let future=self.virtual_call(body,"toCompletableFuture","()Ljava/util/concurrent/CompletableFuture;",&[])?;
        self.virtual_call(future,"join","()Ljava/lang/Object;",&[])
    }

    pub(super) fn http_response(&mut self,req:Value,handler:Value,reply:Reply)->Result<Value>{
        use Value::Null;
        let response=reply.map_err(|msg|Fault::new(IO,msg))?;
        let status=Value::Int(i32::from(response.status().as_u16()));
        let headers=self.response_headers(response.headers())?;
        let bytes=response.into_body();
        let body=match self.text(handler).unwrap_or_default(){
            ""=>self.subscribed_body(handler,status,headers,bytes)?,
            "ofFile"=>self.save_http_body(handler,&bytes)?,
            "discarding"=>Null,
            "ofInputStream"=>self.allocate("java/io/ByteArrayInputStream",Data::Bytes(bytes))?,
            "ofByteArray"=>self.allocate("[B",Data::Bytes(bytes))?,
            "ofString"|"ofLines"=>{
                let charset=self.text(self.field(handler,"charset")).unwrap_or("UTF-8");
                let text=decode(&bytes,charset)?;
                if self.text(handler)?=="ofLines" {
                    let items=text.lines().map(|s|self.string(s)).collect::<Result<_>>()?;
                    self.value_stream("java/util/stream/Stream",items)?
                }else{self.string(text)?}
            }
            "replacing"=>self.field(handler,"replacement"),
            _=>return Err(Fault::new(ILLEGAL,"unsupported HTTP body handler")),
        };
        let reply=self.new_object(RESPONSE)?;
        self.put(reply,"request",req)?;
        self.put(reply,"uri",self.field(req,"uri"))?;
        self.put(reply,"headers",headers)?;
        self.put(reply,"body",body)?;
        self.put(reply,"statusCode",status)?;
        Ok(reply)
    }

    fn copy_http_request(&mut self,source:Value,class:&str)->Result<Value>{
        let output=self.copy_object(source,class)?;
        let headers=self.field(source,"requestHeaders");
        if headers!=Value::Null {
            self.put(output,"requestHeaders",Value::Null)?;
            for (k,values) in self.pairs(headers)?.to_vec() {
                for v in self.vm.heap.values(values)?.to_vec() {self.add_header(output,k,v,false)?;}
            }
        }
        Ok(output)
    }

    fn http_timeout(&mut self,req:Value,client:Value)->Result<Duration>{
        let mut limit=TIMEOUT;
        for field in [self.field(req,"timeout"),self.field(client,"connectTimeout")]{
            if field!=Value::Null{
                let ms=self.virtual_call(field,"toMillis","()J",&[])?.long()?;
                if ms<0 {return Err(Fault::new(ILLEGAL,"negative HTTP timeout"));}
                limit=limit.min(Duration::from_millis(ms.max(1) as u64));
            }
        }
        Ok(limit)
    }

    pub(in crate::java) fn http_client(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let second=||arg(args,1);
        let result=match (m.class,m.name){
            (SUBSCRIPTION,"request")=>{
                let n=first()?.long()?;
                if n<=0{return Err(Fault::new(ILLEGAL,"nonpositive subscription demand"));}
                let count=self.field(this,"demand").long().unwrap_or_default();
                self.put(this,"demand",Value::Long(count.saturating_add(n)))?;
                Null
            }
            (SUBSCRIPTION,"cancel")=>{self.put(this,"cancelled",true.into())?;Null}
            (INFO,"statusCode")=>self.field(this,"statusCode"),
            (HTTP,"newHttpClient")=>self.new_object(HTTP)?,
            (HTTP,"newBuilder")=>self.new_object(CLIENT_BUILDER)?,
            (CLIENT_BUILDER,"connectTimeout"|"followRedirects"|"executor"|"version"|"authenticator"|"proxy"|"cookieHandler"|"priority")=> {
                self.put(this,m.name,first()?)?;
                this
            }
            (CLIENT_BUILDER,"build")=>self.copy_object(this,HTTP)?,
            (HTTP,"connectTimeout"|"executor"|"authenticator"|"proxy"|"cookieHandler") |(REQUEST,"timeout"|"bodyPublisher")
                =>self.boxed(OPTIONAL,self.field(this,if m.name=="bodyPublisher"{"body"}else{m.name}))?,
            (HTTP,"version"|"followRedirects")=>{
                let value=self.field(this,m.name);
                if value!=Null{value}else if m.name=="version"{self.named(VERSION,"HTTP_1_1")?}
                else{self.named(REDIRECT,"NEVER")?}
            }
            (HTTP,"close"|"shutdown"|"shutdownNow")=>{self.put(this,"closed",true.into())?;Null}
            (HTTP,"isTerminated")=>self.field(this,"closed").truth().into(),
            (HTTP,"send"|"sendAsync")=>{
                if self.field(this,"closed").truth(){return Err(Fault::new(IO,"HTTP client is closed"));}
                let request=first()?;
                let handler=second()?;
                let follow=self.text(self.field(this,"followRedirects")).is_ok_and(|s|s!="NEVER");
                let timeout=self.http_timeout(request,this)?;
                let outbound=self.outbound(request,timeout,follow);
                if m.name=="sendAsync" { self.send_async(request,handler,outbound)? }
                else {self.http_response(request,handler,outbound?.send())?}
            }
            (REQUEST,"newBuilder")=>{
                let builder=self.new_object(REQUEST_BUILDER)?;
                if let Some(&uri)=args.first(){self.put(builder,"uri",uri)?;}
                builder
            }
            (REQUEST_BUILDER,"uri"|"timeout"|"expectContinue"|"version")=>{self.put(this,m.name,first()?)?;this}
            (REQUEST_BUILDER,"header"|"setHeader")=>{self.add_header(this,first()?,second()?,m.name=="setHeader")?;this}
            (REQUEST_BUILDER,"headers")=>{
                let values=self.vm.heap.values(first()?)?.to_vec();
                if values.len()%2!=0{return Err(Fault::new(ILLEGAL,"unpaired HTTP headers"));}
                for pair in values.chunks_exact(2){self.add_header(this,pair[0],pair[1],false)?;}
                this
            }
            (REQUEST_BUILDER,"GET"|"POST"|"PUT"|"DELETE"|"HEAD"|"method")=>{
                let (method,body)=if m.name=="method"{(first()?,second()?)}else{(self.string(m.name)?,args.first().copied().unwrap_or(Null))};
                self.put(this,"method",method)?;
                self.put(this,"body",body)?;
                this
            }
            (REQUEST_BUILDER,"copy")=>self.copy_http_request(this,REQUEST_BUILDER)?,
            (REQUEST_BUILDER,"build")=>{
                if self.field(this,"uri")==Null{return Err(Fault::new("java/lang/IllegalStateException","HTTP request URI is missing"));}
                self.copy_http_request(this,REQUEST)?
            }
            (REQUEST,"uri")|(RESPONSE,"request"|"uri"|"body"|"statusCode")=>self.field(this,m.name),
            (REQUEST,"method")=>if self.field(this,"method")==Null {self.vm.heap.intern("GET")?}else{self.field(this,"method")},
            (REQUEST,"expectContinue")=>self.field(this,m.name).truth().into(),
            (REQUEST,"version")=>self.boxed(OPTIONAL,self.field(this,"version"))?,
            (RESPONSE|INFO,"version")=>self.named(VERSION,"HTTP_1_1")?,
            (RESPONSE,"previousResponse")=>self.boxed(OPTIONAL,Null)?,
            (RESPONSE|REQUEST|INFO,"headers")=>{
                let headers=if m.class==REQUEST{self.response_headers(&self.network_headers(this)?)?}else{self.field(this,"headers")};
                let value=self.new_object(HEADERS)?;
                self.put(value,"map",headers)?;
                value
            }
            (HEADERS,"map")=>self.field(this,"map"),
            (HEADERS,"allValues"|"firstValue"|"firstValueAsLong")=>{
                let list=self.response_header(self.field(this,"map"),first()?)?;
                if m.name=="allValues" {if list==Null {self.list(Vec::new())?}else{list}}
                else{
                    let first=self.vm.heap.values(list).ok().and_then(|v|v.first().copied()).unwrap_or_default();
                    if m.name=="firstValueAsLong" {
                        let n=if first==Null{Null}else{Value::Long(self.text(first)?.parse().map_err(|_|Fault::new("java/lang/NumberFormatException","non-integer header"))?)};
                        self.boxed("java/util/OptionalLong",n)?
                    }else{self.boxed(OPTIONAL,first)?}
                }
            }
            (PUBLISHERS,"noBody"|"ofString"|"ofByteArray"|"ofFile")=>{
                let bytes=match m.name{
                    "ofByteArray"=>{
                        let bytes=self.bytes(first()?)?;
                        if args.len()==3{
                            let start=second()?.int()? as usize;
                            let end=start.saturating_add(args[2].int()? as usize);
                            bytes.get(start..end).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","invalid body range"))?.to_vec()
                        }else{bytes.to_vec()}
                    }
                    "ofString"=>{
                        let charset=if args.len()>1 {self.text(second()?)?}else{"UTF-8"};
                        encode(self.text(first()?)?,charset)?
                    }
                    "ofFile"=> self.read_file(&self.file_path(first()?)?)?,
                    _=>Vec::new(),
                };
                self.allocate("java/net/http/HttpRequest$BodyPublisher",Data::Bytes(bytes))?
            }
            ("java/net/http/HttpRequest$BodyPublisher","contentLength")=>Value::Long(self.bytes(this)?.len() as i64),
            (HANDLERS,"ofFile")=>{
                let handler=self.allocate("java/net/http/HttpResponse$BodyHandler",Data::Text(m.name.into()))?;
                self.put(handler,"path",first()?)?;
                if args.len()==1{
                    self.put(handler,"CREATE",true.into())?;
                }else{
                    for option in self.vm.heap.values(second()?)?.to_vec(){
                        let name=self.text(option)?.to_owned();
                        match name.as_str(){
                            "WRITE"|"SPARSE"=>(),
                            "APPEND"|"CREATE"|"CREATE_NEW"|"TRUNCATE_EXISTING"|"SYNC"|"DSYNC"=>self.put(handler,&name,true.into())?,
                            "READ"=>return Err(Fault::new(ILLEGAL,"read option for HTTP output")),
                            _=>return Err(Fault::new("java/lang/UnsupportedOperationException",name)),
                        }
                    }
                    if self.field(handler,"APPEND").truth()&&self.field(handler,"TRUNCATE_EXISTING").truth(){
                        return Err(Fault::new(ILLEGAL,"cannot append and truncate"));
                    }
                }
                handler
            }
            ("java/net/http/HttpResponse$BodySubscribers","ofInputStream")=>self.allocate("java/net/http/HttpResponse$BodySubscriber",Data::Text(m.name.into()))?,
            (HANDLERS,"ofString"|"ofLines"|"ofInputStream"|"discarding"|"replacing"|"ofByteArray")=>{
                let handler=self.allocate("java/net/http/HttpResponse$BodyHandler",Data::Text(m.name.into()))?;
                if let Some(&value)=args.first(){self.put(handler,if m.name=="replacing"{"replacement"}else{"charset"},value)?;}
                handler
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
