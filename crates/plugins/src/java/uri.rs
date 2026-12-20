use std::path::{Path,PathBuf};
use calcite_java_core::{uri::scheme,url_encode};
use percent_encoding::{percent_decode_str,utf8_percent_encode,AsciiSet,CONTROLS};
use ureq::http::Uri;

use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value,reference_type};

pub(super) const URL:&str="java/net/URL";
pub(super) const URI:&str="java/net/URI";

const FILE_ESCAPES:&AsciiSet=&CONTROLS.add(b' ').add(b'?').add(b'#').add(b'%').add(b'"').add(b'<')
    .add(b'>').add(b'\x60').add(b'{').add(b'}').add(b'|').add(b'\\').add(b'^').add(b'[').add(b']');

fn illegal(message:impl Into<String>)->Fault {
    Fault::new("java/lang/IllegalArgumentException",message)
}

pub(super) fn file_url(path:&Path)->Result<String>{
    let path=std::path::absolute(path)?;
    let mut text=path.to_string_lossy().into_owned();
    if cfg!(windows) {text=format!("/{}",text.replace('\\',"/"));}
    if path.is_dir()&&!text.ends_with('/') {text.push('/');}
    Ok(format!("file:{}",utf8_percent_encode(&text,FILE_ESCAPES)))
}

pub(super) fn file_path_text(path: &str) -> &str {
    if cfg!(windows) && matches!(path.as_bytes(), [b'/', b'a'..=b'z' | b'A'..=b'Z', b':', b'/', ..]) {
        &path[1..]
    } else {
        path
    }
}

fn decoded(text:&str)->String{
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

fn split(value:&str,sep:char)->(&str,Option<&str>) {
    value.split_once(sep).map_or((value,None),|(prefix,rest)|(prefix,Some(rest)))
}

fn normalized(path:&str)->String {
    let mut parts=Vec::new();
    let mut popped=false;
    for part in path.split('/') {
        popped=false;
        match part {
            "" | "."=>(),
            ".." if parts.last().is_some_and(|p|*p!="..")=>{parts.pop();popped=true;}
            _=>parts.push(part),
        }
    }
    let mut result=if path.starts_with('/') {"/".to_owned()}else{String::new()};
    result.push_str(&parts.join("/"));
    if !result.is_empty()&&!result.ends_with('/')&&(path.ends_with('/')||path.ends_with("/.")||popped) {result.push('/');}
    result
}

fn hierarchy(text:&str)->Option<(&str,&str,&str,&str)>{
    let (head,suffix)=text.split_at(text.find(['?','#']).unwrap_or(text.len()));
    let (protocol,rest)=if scheme(head).ok().flatten().is_some(){
        let (scheme,rest)=head.split_once(':')?;
        if !rest.starts_with('/'){return None;}
        (scheme,rest)
    }else{("",head)};
    let (authority,path)=rest.split_at(rest.strip_prefix("//").map_or(0,|s|2+s.find('/').unwrap_or(s.len())));
    Some((protocol,authority,path,suffix))
}

fn normalized_uri(text:&str,base:Option<&str>)->Option<String>{
    let (scheme,authority,path,suffix)=hierarchy(text)?;
    let child=normalized(path);
    let mut result=if let Some(base)=base{
        let (protocol,host,parent,_)=hierarchy(base)?;
        if !scheme.eq_ignore_ascii_case(protocol)||host!=authority{return None;}
        let parent=normalized(parent);
        if child==parent{String::new()}else{
            let tail=child.strip_prefix(&parent)?;
            if parent.ends_with('/'){tail.to_owned()}else{tail.strip_prefix('/')?.to_owned()}
        }
    }else{
        if path==child{return None;}
        let prefix=&text[..text.len()-path.len()-suffix.len()];
        format!("{prefix}{child}")
    };
    if (base.is_some()||scheme.is_empty())&&result.split('/').next()?.contains(':'){result.insert_str(0,"./");}
    result.push_str(suffix);
    Some(result)
}

pub(super) fn resolve(base:&str,other:&str)->Result<String> {
    if scheme(other).map_err(|e|illegal(e.message(other)))?.is_some(){return Ok(other.to_owned());}
    let (base,_)=split(base,'#');
    if other.starts_with('#'){return Ok(format!("{base}{other}"));}
    let (base,_)=split(base,'?');
    let (protocol,rest)=base.split_once(':').map_or(("",base),|(p,r)|(&base[..p.len()+1],r));
    if other.starts_with("//"){return Ok(format!("{protocol}{other}"));}
    let start=rest.strip_prefix("//").map_or(0,|s|2+s.find('/').unwrap_or(s.len()));
    let (authority,path)=rest.split_at(start);
    let parent=if path.is_empty() && !authority.is_empty() {"/"}
        else {path.rfind('/').map_or("",|end|&path[..=end])};
    let cut=other.find(['?','#']).unwrap_or(other.len());
    let (child,suffix)=other.split_at(cut);
    let path=if child.starts_with('/') {normalized(child)} else {normalized(&format!("{parent}{child}"))};
    Ok(format!("{protocol}{authority}{path}{suffix}"))
}

impl Execution<'_>{
    pub(super) fn local_path(&self,source:Value)->Result<PathBuf>{
        let text=self.text(source)?;
        if !matches!(self.vm.heap.class(source)?,URI|URL) {return Ok(PathBuf::from(text));}
        let path=text.strip_prefix("file:").filter(|p|p.starts_with('/')&&!p.contains(['?','#']))
            .ok_or_else(||illegal("expected local file URI"))?;
        let path=if let Some(local)=path.strip_prefix("//") {
            if !local.starts_with('/') {return Err(illegal("non-local file authority"));}
            local
        }else{path};
        let path=decoded(path);
        Ok(PathBuf::from(file_path_text(&path)))
    }

    fn uri_input(&mut self,m:Member<'_>,args:&[Value])->Result<String>{
        let raw=|v:Value| if v==Value::Null {Ok("")} else {self.text(v)};
        let value=match args {
            &[value]=>self.text(value)?.to_owned(),
            &[base,relative] if m.class==URL=>if base==Value::Null {self.text(relative)?.to_owned()}else{resolve(self.text(base)?,self.text(relative)?)?},
            &[protocol,host,file] if m.class==URL=>format!("{}://{}{}",raw(protocol)?,raw(host)?,raw(file)?),
            &[protocol,host,port,file] if m.class==URL=>{
                let port=port.int()?;
                let tail=if port<0 {String::new()}else{format!(":{port}")};
                format!("{}://{}{tail}{}",raw(protocol)?,raw(host)?,raw(file)?)
            }
            &[protocol,path,fragment] if m.class==URI=>{
                let mut text=String::new();
                if protocol!=Value::Null {text.push_str(raw(protocol)?);text.push(':');}
                text.push_str(raw(path)?);
                if fragment!=Value::Null {text.push('#');text.push_str(raw(fragment)?);}
                text.replace(' ',"%20")
            }
            _ if m.class==URI && matches!(args.len(),4|5|7)=>{
                let mut text=String::new();
                let n=args.len();
                if args[0]!=Value::Null {text.push_str(raw(args[0])?);text.push(':');}
                if args[1]!=Value::Null||n==7&&args[2]!=Value::Null {
                    text.push_str("//");
                    if n==7 {
                        if args[1]!=Value::Null {text.push_str(raw(args[1])?);text.push('@');}
                        text.push_str(raw(args[2])?);
                        let port=args[3].int()?;
                        if port>=0 {text.push_str(&format!(":{port}"));}
                    }else{text.push_str(raw(args[1])?);}
                }
                let path=raw(args[n-2-usize::from(n>4)])?;
                text.push_str(&utf8_percent_encode(path,FILE_ESCAPES).to_string());
                if n>4 && args[n-2]!=Value::Null {text.push('?');text.push_str(raw(args[n-2])?);}
                if args[n-1]!=Value::Null {text.push('#');text.push_str(raw(args[n-1])?);}
                text.replace(' ',"%20")
            }
            _=>return Err(Fault::missing(&m)),
        };
        let class=if m.class==URL {"java/net/MalformedURLException"}else if m.name=="create" {"java/lang/IllegalArgumentException"}
            else {"java/net/URISyntaxException"};
        if m.class==URL {
            let prefix=value.split_once(':').map(|p|p.0).ok_or_else(||Fault::new(class,"no protocol"))?;
            if !matches!(prefix.to_ascii_lowercase().as_str(),"http"|"https"|"jar"|"file"|"ftp"|"jrt"){
                return Err(Fault::new(class,"unknown protocol"));
            }
        } else {scheme(&value).map_err(|e|Fault::new(class,e.message(&value)))?;}
        Ok(value)
    }

    fn uri_part(&mut self, m:Member<'_>,this:Value)->Result<Option<Value>>{
        use Value::{Int,Null};
        let text=self.text(this)?;
        let (body,fragment)=split(text,'#');
        let protocol=scheme(body).ok().flatten();
        let ssp=if protocol.is_some(){body.split_once(':').map_or(body,|p|p.1)}else{body};
        let opaque=protocol.is_some()&&!ssp.starts_with('/');
        let (path,query)=split(ssp,'?');
        let (authority,path)=if let Some(raw)=path.strip_prefix("//"){
            let index=raw.find('/').unwrap_or(raw.len());
            (Some(&raw[..index]),&raw[index..])
        }else{(None,path)};
        let uri=body.parse::<Uri>().ok();
        let value=match m.name{
            "parseServerAuthority" if m.class==URI=>{
                if let Some(raw)=authority.filter(|s|!s.is_empty()){
                    let host=raw.rsplit_once('@').map_or(raw,|pair|pair.1);
                    let parsed=host.parse::<ureq::http::uri::Authority>()
                        .map_err(|_|Fault::new("java/net/URISyntaxException","invalid server authority"))?;
                    if parsed.host().is_empty()||parsed.host().contains(['_','@'])||
                        host.strip_prefix(parsed.host()).is_some_and(|port|!port.trim_start_matches(':').bytes().all(|c|c.is_ascii_digit())){
                        return Err(Fault::new("java/net/URISyntaxException","invalid host or port"));
                    }
                }
                return Ok(Some(this));
            }
            "getHost"=>uri.as_ref().and_then(Uri::host),
            "getAuthority"|"getRawAuthority"=>authority.filter(|s|!s.is_empty()),
            "getScheme"|"getProtocol"=>protocol.as_deref(),
            "getPath"|"getRawPath" if m.class==URI&&opaque=>None,
            "getPath"|"getRawPath"=>Some(path),
            "getSchemeSpecificPart"|"getRawSchemeSpecificPart"=>Some(ssp),
            "getRef"|"getFragment"|"getRawFragment"=>fragment,
            "getQuery"|"getRawQuery" if m.class==URI&&opaque=>None,
            "getQuery"|"getRawQuery"=>query,
            "getUserInfo"|"getRawUserInfo"=>authority.and_then(|s|s.split_once('@').map(|p|p.0)),
            "isAbsolute"=>return Ok(Some(protocol.is_some().into())),
            "isOpaque"=>return Ok(Some(opaque.into())),
            "getPort"=>return Ok(Some(Int(uri.as_ref().and_then(Uri::port_u16).map_or(-1,i32::from)))),
            "getDefaultPort"=>return Ok(Some(Int(match protocol.as_deref(){Some("https")=>443,Some("http")=>80,Some("ftp")=>21,_=>-1}))),
            "getFile"=>return self.string(match query{Some(q)=>format!("{path}?{q}"),None=>path.to_owned()}).map(Some),
            "toASCIIString"|"toExternalForm"=>Some(text),
            _=>return Ok(None),
        };
        let Some(value)=value else{
            return if m.class==URL&&m.name=="getHost" {self.vm.heap.intern("").map(Some)}else{Ok(Some(Null))};
        };
        let result=if m.class==URI&&!m.name.starts_with("getRaw")&&m.name!="toASCIIString" {decoded(value)}else{value.to_owned()};
        self.string(result).map(Some)
    }

    pub(super) fn uri_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            ("java/net/IDN","toASCII"|"toUnicode")=>{
                let text=self.text(first()?)?;
                let flags=args.get(1).copied().unwrap_or(Value::Int(0)).int()?;
                if m.name=="toUnicode"{self.string(idna::domain_to_unicode(text).0)?}
                else{
                    let result=if flags&2!=0{idna::domain_to_ascii_strict(text)}
                        else if text.is_ascii(){Ok(text.to_owned())}else{idna::domain_to_ascii(text)};
                    let host=result.map_err(|_|illegal("invalid international domain name"))?;
                    if host.trim_end_matches('.').split('.').any(|label|label.len()>63||label.is_empty()&&host.len()>1){return Err(illegal("invalid host label"));}
                    self.string(host)?
                }
            }
            ("java/net/URLEncoder","encode")=>self.string(url_encode(self.text(first()?)?))?,
            ("java/net/URLDecoder","decode")=>{
                let text=self.text(first()?)?.replace('+'," ");
                for (i,_) in text.match_indices('%'){
                    if !text.as_bytes().get(i+1..i+3).is_some_and(|bytes|bytes.iter().all(u8::is_ascii_hexdigit)){
                        return Err(illegal("invalid escape in encoded string"));
                    }
                }
                self.string(decoded(&text))?
            }
            (URL|URI,"<init>"|"create")=>{
                let text=self.uri_input(m,args)?;
                if this==Null { self.allocate(m.class,Data::Text(text))? }
                else {self.object_mut(this)?.data=Data::Text(text); Null}
            }
            (URI,"normalize"|"relativize")=>{
                let (target,base)=if m.name=="relativize"{(first()?,Some(self.text(this)?))}else{(this,None)};
                match normalized_uri(self.text(target)?,base){
                    Some(text)=>self.allocate(URI,Data::Text(text))?,
                    None=>target
                }
            }
            (URI,"resolve")=>{
                let text=resolve(self.text(this)?,self.text(first()?)?)?;
                self.allocate(URI,Data::Text(text))?
            }
            (URL,"toURI") | (URI,"toURL")=>{
                if m.class==URI&&scheme(self.text(this)?).ok().flatten().is_none(){return Err(illegal("URI is not absolute"));}
                let class=reference_type(m.result()).ok_or_else(||Fault::missing(&m))?;
                self.copy_object(this,class)?
            }
            (URL,"openStream") if self.text(this)?.starts_with("jar:")=>{
                let (source,path)=self.text(this)?[4..].split_once("!/")
                    .ok_or_else(||Fault::new("java/net/MalformedURLException","missing jar entry"))?;
                let owner=self.object(this)?.owner;
                let archive=self.vm.classes.loaders[owner].archives()
                    .find(|jar|file_url(&jar.path).is_ok_and(|url|url==source))
                    .ok_or_else(||Fault::new("java/io/FileNotFoundException","jar outside class loader"))?;
                let bytes=archive.read(path).map_err(Fault::invalid)?
                    .ok_or_else(||Fault::new("java/io/FileNotFoundException",path))?;
                self.stream("java/io/ByteArrayInputStream",bytes)?
            }
            (URL,"openStream") if self.field(this,"resource")!=Null=>{
                let path=self.text(self.field(this,"resource"))?.to_owned();
                self.resource(self.object(this)?.owner,&path)?
            }
            (URL,"openStream") if self.text(this)?.starts_with("file:")=>{
                let local=self.local_path(this)?;
                let text=self.string(local.to_string_lossy().into_owned())?;
                let path=match self.input_path(text){
                    Ok((path,_))=>path,
                    Err(_)=>self.private_path(self.owner,&local)?
                };
                let repository=std::path::absolute(&self.vm.plugins[self.owner].data_dir)?.join(".m2/repository");
                let data=if !path.exists()&&let Ok(relative)=path.strip_prefix(repository){
                    let url=format!("{}{}",calcite_http::artifacts::CENTRAL,relative.to_string_lossy().replace('\\',"/"));
                    if calcite_http::artifacts::library_digest(&url).is_some(){
                        self.download_library(&url)?.ok_or_else(||Fault::new("java/io/FileNotFoundException","missing Maven dependency"))?
                    }else{self.read_file(&path)?}
                }else{self.read_file(&path)?};
                self.allocate("java/io/ByteArrayInputStream",Data::Bytes(data))?
            }
            (URL|URI,_)=>return self.uri_part(m,this),
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
