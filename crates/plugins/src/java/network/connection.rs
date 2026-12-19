use super::{arg,IO,ILLEGAL,TIMEOUT};
use crate::vm::{Execution,Data,Fault,Member,Result,Value};
use std::time::Duration;

const CONNECTION:&str="java/net/URLConnection";
const HTTP:&str="java/net/HttpURLConnection";
const HTTPS:&str="javax/net/ssl/HttpsURLConnection";
const JAR:&str="java/net/JarURLConnection";

impl Execution<'_>{
    fn connect(&mut self,connection:Value)->Result<()> {
        use Value::{Int,Null};
        if self.field(connection,"connected").truth(){return Ok(());}
        let url=self.field(connection,"uri");
        let resource=self.field(url,"resource");
        let stream=if resource!=Null{
            let name=self.text(resource)?.to_owned();
            let stream=self.resource(self.object(url)?.owner,&name)?;
            if stream==Null{return Err(Fault::new("java/io/FileNotFoundException","missing jar entry"));}
            stream
        }else if self.text(url)?.starts_with("file:"){
            self.virtual_call(url,"openStream","()Ljava/io/InputStream;",&[])?
        }else{
            let mut timeout=TIMEOUT;
            for name in ["ConnectTimeout","ReadTimeout"] {
                if let Int(ms)=self.field(connection,name)&&ms>0 {timeout=timeout.min(Duration::from_millis(ms as u64));}
            }
            let follow=self.field(connection,"InstanceFollowRedirects").int().unwrap_or(1)!=0;
            let response=self.outbound(connection,timeout,follow)?.send_connection().map_err(|e|Fault::new(IO,e))?;
            let headers=self.response_headers(response.headers())?;
            self.put(connection,"responseHeaders",headers)?;
            self.put(connection,"responseCode",Int(i32::from(response.status().as_u16())))?;
            let message=self.string(response.status().canonical_reason().unwrap_or_default())?;
            self.put(connection,"responseMessage",message)?;
            self.allocate("java/io/ByteArrayInputStream",Data::Bytes(response.into_body()))?
        };
        self.put(connection,"input",stream)?;
        self.put(connection,"connected",true.into())?;
        Ok(())
    }

    pub(in crate::java) fn url_connection(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let second=||arg(args,1);
        if m.class=="java/net/URL" && matches!(m.name,"openStream"|"openConnection"){
            let scheme=self.text(this)?.split_once(':').map(|s|s.0);
            let class=match scheme{Some("https")=>HTTPS,Some("http")=>HTTP,Some("jar")=>JAR,_=>CONNECTION};
            let connection=self.new_object(class)?;
            let defaults=self.named(CONNECTION,"defaults")?;
            self.put(connection,"UseCaches",self.field(defaults,"UseCaches"))?;
            self.put(connection,"uri",this)?;
            return if m.name=="openStream" {
                self.virtual_call(connection,"getInputStream","()Ljava/io/InputStream;",&[]).map(Some)
            }else{Ok(Some(connection))};
        }
        let result=match m.name{
            "getDefaultUseCaches"|"setDefaultUseCaches" if this!=Null=>{
                let defaults=self.named(CONNECTION,"defaults")?;
                if m.name=="setDefaultUseCaches"{self.put(defaults,"UseCaches",first()?)?;Null}
                else{(self.field(defaults,"UseCaches")!=Int(0)).into()}
            }
            "setDoInput"|"setDoOutput"|"setAllowUserInteraction"|"setUseCaches"|"setIfModifiedSince"|"setInstanceFollowRedirects"
            |"setConnectTimeout"|"setReadTimeout"|"setFixedLengthStreamingMode"|"setChunkedStreamingMode"=>{
                if matches!(m.name,"setConnectTimeout"|"setReadTimeout")&&first()?.int()?<0 {return Err(Fault::new(ILLEGAL,"negative timeout"));}
                self.put(this,&m.name[3..],first()?)?;
                Null
            }
            "getDoInput"|"getDoOutput"|"getAllowUserInteraction"|"getUseCaches"|"getInstanceFollowRedirects"
            |"getConnectTimeout"|"getReadTimeout"=>{
                let value=self.field(this,&m.name[3..]);
                if value==Null{matches!(m.name,"getDoInput"|"getUseCaches"|"getInstanceFollowRedirects").into()}else{value}
            }
            "getURL"=>self.field(this,"uri"),
            "getEntryName" if m.class==JAR=>self.field(self.field(this,"uri"),"resource"),
            "getJarFileURL" if m.class==JAR=>{
                let url=self.text(self.field(this,"uri"))?.strip_prefix("jar:").and_then(|s|s.split_once("!/")).ok_or_else(||Fault::new(IO,"invalid jar URL"))?.0.to_owned();
                self.allocate("java/net/URL",Data::Text(url))?
            }
            "getManifest"|"getMainAttributes"|"getJarEntry" if m.class==JAR=>{
                let jar=self.virtual_call(this,"getJarFile","()Ljava/util/jar/JarFile;",&[])?;
                if m.name=="getJarEntry"{
                    let path=self.field(self.field(this,"uri"),"resource");
                    if path==Null{Null}else{self.virtual_call(jar,"getJarEntry","(Ljava/lang/String;)Ljava/util/jar/JarEntry;",&[path])?}
                }else{
                    let manifest=self.virtual_call(jar,"getManifest","()Ljava/util/jar/Manifest;",&[])?;
                    if m.name=="getManifest"||manifest==Null{manifest}
                    else{self.virtual_call(manifest,"getMainAttributes","()Ljava/util/jar/Attributes;",&[])?}
                }
            }
            "getJarFile" if m.class==JAR=>{
                let url=self.virtual_call(this,"getJarFileURL","()Ljava/net/URL;",&[])?;
                let file=self.local_path(url)?;
                let owner=self.object(self.field(this,"uri"))?.owner;
                self.vm.heap.allocate(owner,"java/util/jar/JarFile",Data::Text(file.to_string_lossy().into_owned()))?
            }
            "setRequestMethod"=>{self.put(this,"method",first()?)?;Null}
            "getRequestMethod"=>if self.field(this,"method")==Null{self.vm.heap.intern("GET")?}else{self.field(this,"method")},
            "addRequestProperty"|"setRequestProperty"=>{self.add_header(this,first()?,second()?,m.name=="setRequestProperty")?; Null}
            "getRequestProperty"=>{
                let headers=self.network_headers(this)?;
                if let Some(header)=headers.get(self.text(first()?)?){self.string(String::from_utf8_lossy(header.as_bytes()).into_owned())?}
                else{Null}
            }
            "disconnect"=>{self.put(this,"connected",false.into())?;self.put(this,"input",Null)?;Null}
            "getOutputStream"=>{
                if !self.field(this,"DoOutput").truth(){return Err(Fault::new("java/net/ProtocolException","output is disabled"));}
                if self.field(this,"method")==Null||self.text(self.field(this,"method"))?=="GET" {
                    let post=self.vm.heap.intern("POST")?;
                    self.put(this,"method",post)?;
                }
                if self.field(this,"body")==Null{
                    let stream=self.allocate("java/io/ByteArrayOutputStream",Data::Bytes(Vec::new()))?;
                    self.put(this,"body",stream)?;
                }
                self.field(this,"body")
            }
            "connect" if self.field(this,"DoOutput").truth()=>Null,
            "connect"|"getResponseCode"|"getResponseMessage"|"getInputStream"|"getErrorStream"|"getContentLength"
            |"getHeaderFieldLong"|"getHeaderFieldInt"|"getContentLengthLong"|"getHeaderField"|"getContentType"|"getContentEncoding"|"getHeaderFields"=>{
                self.connect(this)?;
                let status=self.field(this,"responseCode").int().unwrap_or(200);
                let input=self.field(this,"input");
                match m.name{
                    "getHeaderFieldInt"|"getHeaderFieldLong"=>{
                        let map=self.field(this,"responseHeaders");
                        let list=if map==Null{Null}else{self.response_header(map,first()?)?};
                        self.vm.heap.values(list).ok().and_then(|v|v.last().copied()).and_then(|v|{
                            let text=self.text(v).ok()?.trim();
                            if m.name=="getHeaderFieldLong"{text.parse().ok().map(Value::Long)}else{text.parse().ok().map(Int)}
                        }).unwrap_or(arg(args,1)?)
                    }
                    "getResponseCode"=>Int(status),
                    "getResponseMessage"=>self.field(this,"responseMessage"),
                    "getErrorStream"=>if status>=400 {input}else{Null},
                    "getInputStream" if status>=400=>return Err(Fault::new(if status==404 {"java/io/FileNotFoundException"}else{IO},format!("HTTP status {status}"))),
                    "getInputStream"=>input,
                    "getContentLength"=>Int(self.bytes(input)?.len() as i32),
                    "getContentLengthLong"=>Value::Long(self.bytes(input)?.len() as i64),
                    "getHeaderField"|"getContentType"|"getContentEncoding"|"getHeaderFields"=>{
                        let map=self.field(this,"responseHeaders");
                        if m.name=="getHeaderFields" {if map==Null {self.empty_collection("Ljava/util/Map;")?}else{map}}
                        else if map==Null {Null}
                        else {
                            let name=match m.name {
                                "getContentType"=>self.vm.heap.intern("content-type")?,
                                "getContentEncoding"=>self.vm.heap.intern("content-encoding")?,
                                _=>first()?,
                            };
                            let list=self.response_header(map,name)?;
                            self.vm.heap.values(list).ok().and_then(|v|v.last().copied()).unwrap_or(Null)
                        }
                    }
                    _=>Null,
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
