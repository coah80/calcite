use super::{Artifact,Execution,Result,error};
use crate::java::arg;
use crate::vm::{Member,Value};

const COLLECTOR:&str="com/alessiodp/libby/maven/resolver/TransitiveDependencyCollector";
const ENTRY:&str="java/util/AbstractMap$SimpleEntry";

impl Execution<'_>{
    pub(crate) fn libby_collector(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class!=COLLECTOR{return Ok(None);}
        match (m.name,m.descriptor){
            ("<init>","(Ljava/nio/file/Path;)V")=>Ok(Some(Value::Null)),
            ("findTransitiveDependencies",descriptor) if descriptor.starts_with("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;")=>{
                let owner=self.object(this)?.owner;
                self.in_loader(owner,|exec|exec.transitive_dependencies(args)).map(Some)
            }
            _=>Ok(None),
        }
    }

    fn transitive_dependencies(&mut self,args:&[Value])->Result<Value>{
        let mut fields=Vec::with_capacity(4);
        for index in 0..4{
            let value=arg(args,index)?;
            fields.push(if value==Value::Null{String::new()}else{self.text(value)?.to_owned()});
        }
        let [group,name,version,classifier]=<[String;4]>::try_from(fields).map_err(|_|error("invalid Maven artifact arguments"))?;
        let root=Artifact::parse(&format!("{group}:{name}:jar:{classifier}:{version}"))?;
        let source=arg(args,4)?;
        let source=if self.is_instance(source,"java/util/stream/Stream")?{
            self.virtual_call(source,"toList","()Ljava/util/List;",&[])?
        }else{source};
        let mut repositories=Vec::new();
        for item in self.iterable_items(source)?{
            let url=if self.is_instance(item,"java/lang/String")?{item}else{
                self.virtual_call(item,"getUrl","()Ljava/lang/String;",&[])?
            };
            repositories.push(self.text(url)?.to_owned());
        }
        let mut entries=Vec::new();
        for (artifact,repository) in self.list_artifacts(vec![root],&repositories)?{
            let value=self.new_object("org/eclipse/aether/artifact/DefaultArtifact")?;
            let parts=[&artifact.group,&artifact.name,&artifact.classifier,&artifact.extension,&artifact.version];
            let parts=parts.into_iter().map(|part|self.string(part.as_str())).collect::<Result<Vec<_>>>()?;
            self.invoke(Member::new("org/eclipse/aether/artifact/DefaultArtifact","<init>",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),Some(value),&parts,true)?;
            let repository=self.string(repository)?;
            let entry=self.new_object(ENTRY)?;
            self.invoke(Member::new(ENTRY,"<init>","(Ljava/lang/Object;Ljava/lang/Object;)V"),Some(entry),&[value,repository],true)?;
            entries.push(entry);
        }
        self.list(entries)
    }
}
