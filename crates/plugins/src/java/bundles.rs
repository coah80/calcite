use calcite_java_core::properties;
use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const BUNDLE:&str="java/util/ResourceBundle";
pub(super) const PROPERTIES:&str="java/util/PropertyResourceBundle";
pub(super) const LIST:&str="java/util/ListResourceBundle";
const CONTROL:&str="java/util/ResourceBundle$Control";
use super::locale::LOCALE;

pub(super) fn native(name:&str)->bool{matches!(name,BUNDLE|PROPERTIES|LIST|CONTROL)}

fn missing(key:&str)->Fault{Fault::new("java/util/MissingResourceException",key)}

fn bundle_name(base:&str,locale:&str)->String{
    if locale.is_empty(){base.into()}else{format!("{base}_{locale}")}
}

fn candidates(locale:&str)->Vec<&str>{
    let mut names=vec![locale];
    let mut region=locale;
    while let Some((short,_))=region.rsplit_once('_'){
        names.push(short);
        region=short;
    }
    if !region.is_empty(){names.push("");}
    names
}

impl Execution<'_>{
    fn fill_bundle(&mut self,this:Value,bytes:Vec<u8>)->Result<()>{
        let contents=String::from_utf8(bytes).unwrap_or_else(|error|properties::decode_latin1(error.as_bytes()));
        self.charge(contents.len())?;
        let map=properties::parse(&contents).map_err(|_|Fault::new("java/lang/IllegalArgumentException","invalid escape in resource bundle"))?;
        let mut pairs=Vec::with_capacity(map.len());
        for (key,value) in map{pairs.push((self.string(key)?,self.string(value)?));}
        self.vm.heap.reserve(pairs.capacity()*size_of::<(Value,Value)>())?;
        self.object_mut(this)?.data=Data::Map(pairs);
        Ok(())
    }

    fn load_bundle(&mut self,args:&[Value])->Result<Value>{
        let base=arg(args,0)?;
        let name=self.text(base)?.to_owned();
        let mut locale="en_US".to_owned();
        let mut control=Value::Null;
        let mut loader=self.loader_object(self.owner)?;
        for &value in &args[1..]{
            if self.is_instance(value,LOCALE)?{locale=self.text(value)?.to_owned();}
            else if self.is_instance(value,CONTROL)?{control=value;}
            else if self.is_instance(value,"java/lang/ClassLoader")?{loader=value;}
        }
        if locale.len()>128||name.len()>4096{return Err(missing(&name));}
        let mut cached=self.field(loader,"bundles");
        if cached==Value::Null{
            cached=self.allocate("java/util/HashMap",Data::Map(Vec::new()))?;
            self.put(loader,"bundles",cached)?;
        }
        let key=self.string(format!("{name}\0{locale}"))?;
        if let Some(&(_,bundle))=self.pairs(cached)?.iter().find(|(k,_)|self.equal(*k,key)){return Ok(bundle);}
        let owner=self.object(loader)?.owner;
        let mut parent=Value::Null;
        for language in candidates(&locale).into_iter().rev(){
            let ty=bundle_name(&name,language).replace('.',"/");
            let id=self.named(LOCALE,language)?;
            let bundle=if control!=Value::Null{
                let format=self.string("java.properties")?;
                self.virtual_call(control,"newBundle","(Ljava/lang/String;Ljava/util/Locale;Ljava/lang/String;Ljava/lang/ClassLoader;Z)Ljava/util/ResourceBundle;",&[base,id,format,loader,false.into()])?
            }else if self.vm.classes.find(owner,&ty)?.is_some()&&self.vm.classes.is_a(owner,&ty,BUNDLE)?{
                self.in_loader(owner,|exec|exec.construct(&ty))?
            }else if let Some(bytes)=self.vm.classes.loaders[owner].read(&format!("{ty}.properties"))?{
                let bundle=self.new_object(PROPERTIES)?;
                self.fill_bundle(bundle,bytes)?;
                bundle
            }else{continue;};
            if bundle==Value::Null{continue;}
            self.put(bundle,"locale",id)?;
            self.put(bundle,"base",base)?;
            if parent!=Value::Null{self.put(bundle,"parent",parent)?;}
            parent=bundle;
        }
        if parent==Value::Null{return Err(missing(&name));}
        self.map_put(cached,key,parent)?;
        Ok(parent)
    }

    fn bundle_pairs(&mut self,this:Value)->Result<&[(Value,Value)]>{
        if !self.field(this,"loaded").truth()&&self.is_instance(this,LIST)?{
            let entries=self.virtual_call(this,"getContents","()[[Ljava/lang/Object;",&[])?;
            let mut pairs=Vec::new();
            for &item in self.vm.heap.values(entries)?.iter(){
                let pair=self.vm.heap.values(item)?;
                pairs.push((arg(&pair,0)?,arg(&pair,1)?));
            }
            self.vm.heap.reserve(pairs.capacity()*size_of::<(Value,Value)>())?;
            self.object_mut(this)?.data=Data::Map(pairs);
            self.put(this,"loaded",true.into())?;
        }
        self.pairs(this)
    }

    fn bundle_value(&mut self,mut bundle:Value,key:Value,local:bool)->Result<Value>{
        for _ in 0..64{
            if bundle==Value::Null{break;}
            let value=if !local&&let Some(found)=self.override_call(bundle,"handleGetObject","(Ljava/lang/String;)Ljava/lang/Object;",&[key])?{found}
            else{
                let name=self.text(key)?.to_owned();
                self.bundle_pairs(bundle)?.to_vec().into_iter().find_map(|(k,v)|(self.text(k).ok()==Some(&name)).then_some(v)).unwrap_or_default()
            };
            if value!=Value::Null||local{return Ok(value);}
            bundle=self.field(bundle,"parent");
        }
        Ok(Value::Null)
    }

    pub(super) fn resource_bundle(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (CONTROL,"<init>")=>Null,
            (CONTROL,"getControl"|"getNoFallbackControl")=>{
                let control=self.new_object(CONTROL)?;
                self.put(control,"formats",first()?)?;
                self.put(control,"fallback",(m.name=="getControl").into())?;
                control
            }
            (CONTROL,"getFormats")=>self.field(this,"formats"),
            (CONTROL,"toBundleName")=>{
                let name=bundle_name(self.text(first()?)?,self.text(arg(args,1)?)?);
                self.string(name)?
            }
            (CONTROL,"toResourceName")=>self.string(format!("{}.{}",self.text(first()?)?.replace('.',"/"),self.text(arg(args,1)?)?))?,
            (CONTROL,"getCandidateLocales")=>{
                let locale=self.text(arg(args,1)?)?.to_owned();
                let items=candidates(&locale).into_iter().map(|name|self.named(LOCALE,name)).collect::<Result<Vec<_>>>()?;
                self.list(items)?
            }
            (CONTROL,"newBundle")=>{
                let ty=bundle_name(self.text(first()?)?,self.text(arg(args,1)?)?).replace('.',"/");
                let loader=self.object(arg(args,3)?)?.owner;
                if self.text(arg(args,2)?)?=="java.class"{
                    if self.vm.classes.find(loader,&ty)?.is_some(){self.in_loader(loader,|exec|exec.construct(&ty))?}else{Null}
                }else if let Some(bytes)=self.vm.classes.loaders[loader].read(&format!("{ty}.properties"))?{
                    let value=self.new_object(PROPERTIES)?;
                    self.fill_bundle(value,bytes)?;
                    value
                }else{Null}
            }
            (CONTROL,_)=>return Ok(None),
            (PROPERTIES,"<init>")=>{
                let bytes=self.remaining_bytes(first()?)?;
                self.fill_bundle(this,bytes)?;
                Null
            }
            (_,"<init>")=>{self.object_mut(this)?.data=Data::Map(Vec::new());Null}
            (_,"getBundle")=>self.load_bundle(args)?,
            (_,"clearCache")=>{
                let loader=if args.is_empty(){self.loader_object(self.owner)?}else{first()?};
                self.put(loader,"bundles",Null)?;
                Null
            }
            (_,"setParent")=>{self.put(this,"parent",first()?)?;Null}
            (_,"getBaseBundleName")=>self.field(this,"base"),
            (_,"getLocale")=>self.field(this,"locale"),
            (_,"getKeys"|"keySet"|"handleKeySet")=>{
                let mut keys=Vec::new();
                let mut bundle=this;
                for _ in 0..64{
                    if bundle==Null{break;}
                    for (key,_) in self.bundle_pairs(bundle)?.to_vec(){
                        if !keys.iter().any(|&k|self.equal(k,key)){keys.push(key);}
                    }
                    if m.name=="handleKeySet"{break;}
                    bundle=self.field(bundle,"parent");
                }
                if m.name=="getKeys"{self.enumeration(keys)?}else{self.set(keys)?}
            }
            (_,"handleGetObject"|"getObject"|"getString"|"getStringArray"|"containsKey")=>{
                let key=first()?;
                let value=self.bundle_value(this,key,m.name=="handleGetObject")?;
                if m.name=="containsKey"{(value!=Null).into()}
                else if value==Null&&m.name!="handleGetObject"{return Err(missing(self.text(key)?));}
                else{value}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
