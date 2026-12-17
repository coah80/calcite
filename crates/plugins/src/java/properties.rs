use super::{arg,maven};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const DEFAULTS:&[(&str,&str)]=&[
    ("org.bukkit.plugin.java.LibraryLoader.centralURL",maven::CENTRAL),
    ("worldedit.bukkit.adapter",crate::api::worldedit::PUBLIC_NAME),
    ("user.language","en"),
    ("user.country","US"),
    ("user.timezone","UTC"),
    ("line.separator","\n"),
    ("file.separator",std::path::MAIN_SEPARATOR_STR),
    ("file.encoding","UTF-8"),
    ("native.encoding","UTF-8"),
    ("java.version","25"),
    ("java.vendor","Calcite"),
    ("java.vm.vendor","Calcite"),
    ("java.specification.vendor","Oracle Corporation"),
    ("java.specification.version","25"),
    ("java.class.version","69.0"),
    ("java.vm.name","Calcite"),
    ("os.name",std::env::consts::OS),
    ("os.arch",std::env::consts::ARCH),
];

impl Execution<'_>{
    fn defaults(&self)->impl Iterator<Item=(&str,&str)>{
        DEFAULTS.iter().copied()
            .chain(self.vm.plugins[self.principal].data_dir.to_str().map(|v|("user.home",v)))
            .chain(self.vm.working_directory.as_deref().map(|v|("user.dir",v)))
    }

    pub(super) fn virtual_property(&self,name:&str)->Option<&str>{
        let properties=self.vm.plugins[self.principal].properties;
        if properties==Value::Null{return self.defaults().find(|(k,_)|*k==name).map(|(_,v)|v);}
        self.pairs(properties).ok()?.iter().find(|(k,_)|self.text(*k).ok()==Some(name)).and_then(|(_,v)|self.text(*v).ok())
    }

    fn system_properties(&mut self)->Result<Value>{
        let existing=self.vm.plugins[self.principal].properties;
        if existing!=Value::Null{return Ok(existing);}
        let values=self.defaults().map(|(k,v)|(k.to_owned(),v.to_owned())).collect::<Vec<_>>();
        let mut pairs=Vec::with_capacity(values.len());
        for (k,v) in values{pairs.push((self.string(k)?,self.string(v)?));}
        let properties=self.allocate("java/util/Properties",Data::Map(pairs))?;
        self.vm.plugins[self.principal].properties=properties;
        Ok(properties)
    }

    pub(super) fn system_property(&mut self,m:Member<'_>,args:&[Value])->Result<Value>{
        match m.name{
            "getProperties"=>return self.system_properties(),
            "setProperties"=>{
                let map=arg(args,0)?;
                if map!=Value::Null{self.pairs(map)?;}
                self.vm.plugins[self.principal].properties=map;
                return Ok(Value::Null);
            }
            _=>{}
        }
        let key=arg(args,0)?;
        let name=self.text(key)?;
        if name.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","empty property name"));}
        if m.name=="getProperty"{
            return match self.virtual_property(name){
                Some(value)=>self.string(value.to_owned()),
                None=>Ok(args.get(1).copied().unwrap_or_default()),
            };
        }
        if name.len()>512{return Err(Fault::invalid("property name too long"));}
        let map=self.system_properties()?;
        if m.name=="clearProperty"{
            return self.virtual_call(map,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[key]);
        }
        let value=arg(args,1)?;
        if self.text(value)?.len()>8192||self.pairs(map)?.len()>=1024&&self.collection_index(map,key)?.is_none(){
            return Err(Fault::invalid("property limit exceeded"));
        }
        self.map_put(map,key,value)
    }
}
