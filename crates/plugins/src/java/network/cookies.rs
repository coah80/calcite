use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::java) const MANAGER:&str="java/net/CookieManager";
pub(in crate::java) const POLICY:&str="java/net/CookiePolicy";
pub(in crate::java) const STORE:&str="java/net/CookieStore";

fn domain_matches(host:&str,domain:&str)->bool{
    host==domain||domain.contains('.')&&host.strip_suffix(domain).is_some_and(|s|s.ends_with('.'))
}

impl Execution<'_>{
    fn cookie_headers(&mut self,manager:Value,method:&str,args:&[Value])->Result<Value>{
        use Value::{Long,Null};
        let uri=arg(args,0)?;
        let headers=arg(args,1)?;
        if uri==Null||headers==Null{return Err(Fault::new("java/lang/IllegalArgumentException","missing cookie URI or headers"));}
        if self.text(uri)?.is_empty(){
            return if method=="put"{Ok(Null)}else{self.empty_collection("Ljava/util/Map;")};
        }
        let parsed=self.text(uri)?.parse::<ureq::http::Uri>().map_err(|_|Fault::new("java/lang/IllegalArgumentException","invalid cookie URI"))?;
        let host=parsed.host().unwrap_or_default().to_ascii_lowercase();
        let path=parsed.path();
        let store=self.field(manager,"store");
        let now=crate::java::monotonic_nanos();
        if method=="get"{
            let mut values=Vec::new();
            for (_,cookie) in self.pairs(store)?.to_vec(){
                let domain=self.text(self.field(cookie,"domain")).unwrap_or_default();
                let prefix=self.text(self.field(cookie,"path")).unwrap_or("/");
                if self.field(cookie,"expires").long().unwrap_or(i64::MAX)<=now
                    ||self.field(cookie,"secure").truth()&&parsed.scheme_str()!=Some("https")
                    ||!domain_matches(&host,domain)||self.field(cookie,"hostOnly").truth()&&domain!=host
                    ||!path.starts_with(prefix)||!prefix.ends_with('/')&&path.len()>prefix.len()&&!path[prefix.len()..].starts_with('/'){continue;}
                values.push(self.string(self.text(cookie)?.to_owned())?);
            }
            let name=self.string("Cookie")?;
            let list=self.list(values)?;
            return self.allocate("java/util/LinkedHashMap",Data::Map(vec![(name,list)]));
        }
        let policy=self.field(manager,"policy");
        if self.text(policy).ok()==Some("ACCEPT_NONE"){return Ok(Null);}
        for (key,lines) in self.map_items(headers)?{
            if !self.text(key).is_ok_and(|s|s.eq_ignore_ascii_case("Set-Cookie")||s.eq_ignore_ascii_case("Set-Cookie2")){continue;}
            for line in self.iterable_items(lines)?{
                let text=self.text(line)?.to_owned();
                let mut parts=text.split(';').map(str::trim);
                let Some(pair)=parts.next()else{continue};
                let Some((name,value))=pair.split_once('=')else{continue};
                if name.is_empty()||pair.contains(['\r','\n']){continue;}
                let mut domain=host.clone();
                let mut host_only=true;
                let mut prefix=&path[..path.rfind('/').map_or(0,|i|i+1)];
                let mut secure=false;
                let mut expires=i64::MAX;
                for part in parts{
                    let (key,value)=part.split_once('=').unwrap_or((part,""));
                    match key.to_ascii_lowercase().as_str(){
                        "domain"=>{domain=value.trim_start_matches('.').to_ascii_lowercase();host_only=false;}
                        "path" if value.starts_with('/')=>prefix=value,
                        "secure"=>secure=true,
                        "max-age"=>if let Ok(secs)=value.parse::<i64>(){expires=now.saturating_add(secs.saturating_mul(1_000_000_000));}
                        _=>()
                    }
                }
                if host.is_empty()||domain.is_empty()||!domain_matches(&host,&domain){continue;}
                let cookie=self.allocate("java/net/HttpCookie",Data::Text(pair.to_owned()))?;
                for (key,text) in [("name",name),("value",value),("domain",&domain),("path",prefix)]{
                    let v=self.string(text)?;
                    self.put(cookie,key,v)?;
                }
                self.put(cookie,"hostOnly",host_only.into())?;
                self.put(cookie,"secure",secure.into())?;
                self.put(cookie,"expires",Long(expires))?;
                if self.text(policy).is_err()&&!self.virtual_call(policy,"shouldAccept","(Ljava/net/URI;Ljava/net/HttpCookie;)Z",&[uri,cookie])?.truth(){continue;}
                if let Some(i)=self.pairs(store)?.iter().position(|&(_,v)|["name","domain","path"].iter().all(|k|self.equal(self.field(v,k),self.field(cookie,k)))){
                    self.pairs_mut(store)?.remove(i);
                }
                if expires>now{
                    self.vm.heap.reserve(size_of::<(Value,Value)>())?;
                    self.pairs_mut(store)?.push((uri,cookie));
                }
            }
        }
        Ok(Null)
    }

    pub(in crate::java) fn cookies(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match (m.class,m.name){
            (MANAGER,"<init>")=>{
                let store=match args.first().copied().unwrap_or(Null){
                    Null=>self.allocate(STORE,Data::Map(Vec::new()))?,
                    custom=>custom
                };
                let policy=match args.get(1).copied().unwrap_or(Null){
                    Null=>self.named(POLICY,"ACCEPT_ORIGINAL_SERVER")?,
                    custom=>custom
                };
                self.put(this,"store",store)?;
                self.put(this,"policy",policy)?;
                Null
            }
            (MANAGER|"java/net/CookieHandler","get"|"put")=>self.cookie_headers(this,m.name,args)?,
            ("java/net/HttpCookie","getName"|"getValue"|"getPath"|"getDomain"|"getSecure")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (MANAGER,"getCookieStore")=>self.field(this,"store"),
            (MANAGER,"setCookiePolicy")=>{
                let policy=arg(args,0)?;
                if policy!=Null{self.put(this,"policy",policy)?;}
                Null
            }
            (STORE,"getCookies"|"getURIs"|"get")=>{
                let mut values=Vec::new();
                for &(uri,cookie) in self.pairs(this)?{
                    if m.name=="get"&&!self.equal(uri,arg(args,0)?){continue;}
                    if m.name=="getURIs"{
                        if uri!=Null&&!values.iter().any(|&key|self.equal(key,uri)){values.push(uri);}
                    }else{values.push(cookie);}
                }
                let result=self.list(values)?;
                if m.name!="getURIs"{self.put(result,"immutable",true.into())?;}
                result
            }
            (STORE,"add"|"remove")=>{
                let uri=arg(args,0)?;
                let cookie=arg(args,1)?;
                if cookie==Null{return Err(Fault::null());}
                let old=self.pairs(this)?.iter().position(|&(_,v)|self.equal(v,cookie));
                if let Some(i)=old{self.pairs_mut(this)?.remove(i);}
                if m.name=="remove"{old.is_some().into()}else{
                    self.vm.heap.reserve(size_of::<(Value,Value)>())?;
                    self.pairs_mut(this)?.push((uri,cookie));
                    Null
                }
            }
            (STORE,"removeAll")=>{
                let entries=self.pairs_mut(this)?;
                let changed=!entries.is_empty();
                entries.clear();
                changed.into()
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
