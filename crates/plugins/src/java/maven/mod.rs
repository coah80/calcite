mod artifact;
mod libby;
mod pom;
mod resolve;
pub(super) mod version;

use ristretto_classfile::{Constant,ConstantPool,byte_reader::ByteReader};

use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use artifact::Artifact;

pub(super) use calcite_http::artifacts::CENTRAL;
pub(super) const RESOLVER:&str="io/papermc/paper/plugin/loader/library/impl/MavenLibraryResolver";
const LIBRARY:&str="io/papermc/paper/plugin/loader/library/ClassPathLibrary";
const BUILDER:&str="io/papermc/paper/plugin/loader/PluginClasspathBuilder";
const STORE:&str="io/papermc/paper/plugin/loader/library/LibraryStore";
const JAR:&str="io/papermc/paper/plugin/loader/library/impl/JarLibrary";
const CONTEXT:&str="io/papermc/paper/plugin/bootstrap/PluginProviderContext";
const LOADER:&str="io/papermc/paper/plugin/loader/PluginLoader";
const ARTIFACT:&str="org/eclipse/aether/artifact/Artifact";
const DEFAULT:&str="org/eclipse/aether/artifact/DefaultArtifact";
const DEPENDENCY:&str="org/eclipse/aether/graph/Dependency";
const REPOSITORY:&str="org/eclipse/aether/repository/RemoteRepository";
const REMOTE:&str="org/eclipse/aether/repository/RemoteRepository$Builder";
const FAILURE:&str="io/papermc/paper/plugin/loader/library/LibraryLoadingException";

fn error(message:impl Into<String>)->Fault{
    Fault::new(FAILURE,message.into())
}

pub(super) fn native(name:&str)->bool{
    matches!(name,RESOLVER|LIBRARY|BUILDER|STORE|JAR|CONTEXT|LOADER|ARTIFACT|DEFAULT|DEPENDENCY|REPOSITORY|REMOTE|FAILURE)
}

fn references_nbt(jar:&crate::archive::Archive)->Result<bool>{
    const MODULE:&str="net/kyori/adventure/nbt/";
    let unshaded=|constant:&Constant<'_>|matches!(constant,Constant::Utf8(text)
        if text.as_str().and_then(|text|text.strip_prefix(MODULE)).is_some_and(|rest|!rest.starts_with("api/")));
    for name in jar.paths().filter(|name|name.ends_with(".class")){
        let Some(bytes)=jar.read(name).map_err(error)? else{continue};
        if bytes.len()<10||!bytes.windows(MODULE.len()).any(|window|window==MODULE.as_bytes()){continue;}
        let Ok(pool)=ConstantPool::from_bytes(&mut ByteReader::new(&bytes[8..])) else{continue};
        if pool.iter().any(unshaded){return Ok(true);}
    }
    Ok(false)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(RESOLVER|JAR,LIBRARY)|(DEFAULT,ARTIFACT)|(FAILURE,"java/lang/Exception"))
}

impl Execution<'_>{
    pub(crate) fn platform_libraries(&mut self)->Result<()>{
        let jar=&self.vm.classes.loaders[self.owner].jar;
        let info=&self.vm.plugins[self.owner].info;
        let guice=info.platform==crate::Platform::Velocity&&!jar.has("com/google/inject/Guice.class")
            &&jar.has("jakarta/inject/Inject.class")&&jar.has("org/aopalliance/intercept/MethodInvocation.class")
            &&jar.read(&format!("{}.class",info.main)).map_err(error)?
            .is_some_and(|bytes|bytes.windows(b"Lcom/google/inject/Injector;".len()).any(|w|w==b"Lcom/google/inject/Injector;"));
        let required=if guice{Some("com.google.inject:guice:7.0.0")}
            else if jar.paths().any(|name|name.ends_with("com/google/inject/Guice.class"))&&!jar.has("com/google/common/base/Stopwatch.class"){
                Some("com.google.guava:guava:33.8.0-jre")
            }else{None};
        let nbt=!jar.has("net/kyori/adventure/nbt/BinaryTag.class")&&references_nbt(jar)?;
        if let Some(required)=required{self.resolve_artifacts(vec![Artifact::parse(required)?],vec![CENTRAL.into()])?;}
        if nbt{
            const NBT:&str="net.kyori:adventure-nbt:4.25.0";
            match self.resolve_artifacts(vec![Artifact::parse(NBT)?],vec![CENTRAL.into()]){
                Err(fault) if fault.class.is_empty()=>return Err(fault),
                Err(fault)=>self.log(crate::Log::Warn,&format!("Skipped optional library {NBT}: {}",fault.message)),
                Ok(())=>{}
            }
        }
        Ok(())
    }

    pub(crate) fn setup_classpath(&mut self,loader:Option<String>)->Result<()>{
        let meta=&self.vm.plugins[self.owner].info.metadata;
        if meta["paper-skip-libraries"].as_bool()!=Some(true)&&let Some(libraries)=meta["libraries"].as_array(){
            let dependencies=libraries.iter().map(|v|Artifact::parse(v.as_str().ok_or_else(||error("expected a library coordinate"))?)).collect::<Result<Vec<_>>>()?;
            self.resolve_artifacts(dependencies,vec![CENTRAL.into()])?;
        }
        let Some(loader)=loader else{return Ok(())};
        let loader=self.construct(&loader.replace('.',"/"))?;
        let builder=self.new_object(BUILDER)?;
        self.virtual_call(loader,"classloader","(Lio/papermc/paper/plugin/loader/PluginClasspathBuilder;)V",&[builder])?;
        let store=self.new_object(STORE)?;
        for library in self.library_values(builder,"libraries")?{
            self.virtual_call(library,"register","(Lio/papermc/paper/plugin/loader/library/LibraryStore;)V",&[store])?;
        }
        Ok(())
    }

    fn library_values(&self,object:Value,key:&str)->Result<Vec<Value>>{
        let list=self.field(object,key);
        if list==Value::Null{return Ok(Vec::new());}
        Ok(self.vm.heap.values(list)?.into_owned())
    }

    fn add_library_value(&mut self,object:Value,key:&str,value:Value)->Result<()>{
        if value==Value::Null{return Err(Fault::null());}
        let list=self.field(object,key);
        if list==Value::Null{
            let list=self.list(vec![value])?;
            self.put(object,key,list)
        }else{
            if self.vm.heap.values(list)?.len()>=128{return Err(error("too many library declarations"));}
            self.vm.heap.append_element(list,value)
        }
    }

    fn create_artifact(&mut self,this:Value,args:&[Value])->Result<()>{
        let arg_text=|idx|self.text(arg(args,idx)?);
        let value=match args.len(){
            1|2=>arg_text(0)?.to_owned(),
            4=>format!("{}:{}:{}:{}",arg_text(0)?,arg_text(1)?,arg_text(2)?,arg_text(3)?),
            5.. =>format!("{}:{}:{}:{}:{}",arg_text(0)?,arg_text(1)?,arg_text(3)?,arg_text(2).unwrap_or(""),arg_text(4)?),
            _=>return Err(error("invalid Maven artifact arguments"))
        };
        let spec=Artifact::parse(&value)?;
        let coordinate=spec.to_string();
        for (name,text) in [("toString",coordinate),("getGroupId",spec.group),("getArtifactId",spec.name),("getClassifier",spec.classifier),("getExtension",spec.extension),("getVersion",spec.version)]{
            let value=self.string(text)?;
            self.put(this,name,value)?;
        }
        Ok(())
    }

    pub(in crate::java) fn classpath_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        Ok(Some(match(m.class,m.name){
            (BUILDER,"getContext")=>self.new_object(CONTEXT)?,
            (BUILDER,"addLibrary")=>{self.add_library_value(this,"libraries",first()?)?;this}
            (STORE,"addLibrary")=>{
                let path=self.file_path(first()?)?;
                self.install_library(&path)?;
                Null
            }
            (JAR,"<init>")=>{self.put(this,"path",first()?)?;Null}
            (JAR,"register")=>{
                let path=self.field(this,"path");
                self.virtual_call(first()?,"addLibrary","(Ljava/nio/file/Path;)V",&[path])?;
                Null
            }
            (RESOLVER,"<init>")=>Null,
            (RESOLVER,"addDependency"|"addRepository")=>{
                self.add_library_value(this,m.name,first()?)?;
                Null
            }
            (RESOLVER,"register")=>{
                let dependencies=self.library_values(this,"addDependency")?.into_iter().map(|dependency|{
                    let artifact=self.field(dependency,"getArtifact");
                    Artifact::parse(self.text(self.field(artifact,"toString"))?)
                }).collect::<Result<Vec<_>>>()?;
                let repositories=self.library_values(this,"addRepository")?.into_iter().map(|repo|self.text(self.field(repo,"getUrl")).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
                self.resolve_artifacts(dependencies,repositories)?;
                Null
            }
            (DEFAULT,"<init>")=>{self.create_artifact(this,args)?;Null}
            (ARTIFACT|DEFAULT,"getBaseVersion")=>self.field(this,"getVersion"),
            (ARTIFACT|DEFAULT,"isSnapshot")=>self.text(self.field(this,"getVersion"))?.ends_with("-SNAPSHOT").into(),
            (ARTIFACT|DEFAULT,"getGroupId"|"getArtifactId"|"getClassifier"|"getExtension"|"getVersion"|"toString")=>self.field(this,m.name),
            (DEPENDENCY,"<init>")=>{
                self.put(this,"getArtifact",first()?)?;
                let scope=arg(args,1)?;
                let scope=if scope==Null{self.string("")?}else{scope};
                self.put(this,"getScope",scope)?;
                self.put(this,"getOptional",args.get(2).copied().unwrap_or(Null))?;
                Null
            }
            (DEPENDENCY,"getArtifact"|"getScope"|"getOptional")=>self.field(this,m.name),
            (REMOTE,"<init>")=>{
                for (i,key) in ["getId","getContentType","getUrl"].into_iter().enumerate(){
                    let value=if args.len()==1{self.field(first()?,key)}else{arg(args,i)?};
                    self.put(this,key,value)?;
                }
                Null
            }
            (REMOTE,"setId"|"setContentType"|"setUrl")=>{
                self.put(this,&format!("get{}",&m.name[3..]),first()?)?;
                this
            }
            (REMOTE,"build")=>{
                let repo=self.new_object(REPOSITORY)?;
                for key in ["getId","getContentType","getUrl"]{self.put(repo,key,self.field(this,key))?;}
                repo
            }
            (REPOSITORY,"getId"|"getContentType"|"getUrl")=>self.field(this,m.name),
            _=>return Ok(None)
        }))
    }
}
