use std::collections::HashSet;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::java::arg;

const PATH:&str="com/google/common/reflect/ClassPath";
pub(super) const RESOURCE:&str="com/google/common/reflect/ClassPath$ResourceInfo";
pub(super) const CLASS:&str="com/google/common/reflect/ClassPath$ClassInfo";
const SET:&str="com/google/common/collect/ImmutableSet";

fn class_name(path:&str)->String{
    path.strip_suffix(".class").unwrap_or(path).replace('/',".")
}

impl Execution<'_>{
    fn scan_resources(&mut self,loader:Value)->Result<Value>{
        let owner=self.object(loader)?.owner;
        let mut names=Vec::new();
        let mut seen=HashSet::new();
        let loaders=&self.vm.classes.loaders;
        let mut bytes=0usize;
        for id in std::iter::once(owner).chain(loaders[owner].imports.iter().copied()){
            for archive in loaders[id].archives(){
                for path in archive.names(){
                    if path=="META-INF/MANIFEST.MF"||path.ends_with('/')||!seen.insert(path){continue;}
                    bytes=bytes.saturating_add(path.len());
                    if names.len()>=65_536||bytes>8*1024*1024{return Err(Fault::invalid("class path too large"));}
                    names.push((id,path.to_owned()));
                }
            }
        }
        let mut resources=Vec::with_capacity(names.len());
        for (id,path) in names{
            let class=if path.ends_with(".class"){CLASS}else{RESOURCE};
            resources.push(self.vm.heap.allocate(id,class,Data::Text(path))?);
        }
        let result=self.allocate(PATH,Data::Values(resources))?;
        self.put(result,"loader",loader)?;
        Ok(result)
    }

    fn resource_set(&mut self,this:Value,method:&str,args:&[Value])->Result<Value>{
        let package=args.first().map(|&v|self.text(v)).transpose()?;
        let mut selected=Vec::new();
        for &item in self.vm.heap.values(this)?.iter(){
            if method!="getResources"{
                if self.vm.heap.class(item)?!=CLASS{continue;}
                let path=self.text(item)?;
                if method!="getAllClasses" && path.contains('$'){continue;}
                if let Some(package)=package{
                    let (source,_)=path.rsplit_once('/').unwrap_or(("",path));
                    let name=source.replace('/',".");
                    if method=="getTopLevelClassesRecursive"{
                        if !package.is_empty()&&name!=package&&!name.strip_prefix(package).is_some_and(|s|s.starts_with('.')){continue;}
                    }else if name!=package{continue;}
                }
            }
            selected.push(item);
        }
        let set=self.allocate(SET,Data::Values(selected))?;
        self.put(set,"immutable",true.into())?;
        Ok(set)
    }

    pub(super) fn class_path(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==PATH{
            return Ok(Some(match m.name{
                "from"=>self.scan_resources(arg(args,0)?)?,
                "getResources"|"getAllClasses"|"getTopLevelClasses"|"getTopLevelClassesRecursive"=>self.resource_set(this,m.name,args)?,
                _=>return Ok(None),
            }));
        }
        let owner=self.object(this)?.owner;
        let name=self.text(this)?.to_owned();
        Ok(Some(match m.name{
            "getResourceName"=>self.string(name)?,
            "url"=>self.resource_url(owner,&name)?,
            "asByteSource"=>{
                let source=self.new_object("com/google/common/io/ByteSource")?;
                self.put(source,"resource",this)?;
                source
            }
            "getName"=>self.string(class_name(&name))?,
            "getPackageName"=>self.string(name.rsplit_once('/').map_or(String::new(),|(package,_)|package.replace('/',".")))?,
            "getSimpleName"=>{
                let simple=name.trim_end_matches(".class").rsplit('/').next().unwrap_or_default();
                let simple=simple.rsplit_once('$').map_or(simple,|(_,s)|s.trim_start_matches(|c:char|c.is_ascii_digit()));
                self.string(simple)?
            }
            "load"=>self.resolve_class(owner,name.strip_suffix(".class").ok_or_else(||Fault::invalid("not a class"))?,false,true)?,
            "toString"=>self.string(if self.vm.heap.class(this)?==CLASS{class_name(&name)}else{name})?,
            _=>return Ok(None),
        }))
    }
}
