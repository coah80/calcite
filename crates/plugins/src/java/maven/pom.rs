use std::collections::HashMap;
use serde::Deserialize;
use super::{Artifact,Result,error};

type Properties=HashMap<String,String>;

#[derive(Default,Deserialize)]
#[serde(default,rename_all="camelCase")]
pub(super) struct Project{
    parent:Option<Coordinate>,
    properties:Properties,
    dependency_management:Management,
    distribution_management:Distribution,
    dependencies:Dependencies,
}

#[derive(Clone,Default,Deserialize)]
#[serde(default,rename_all="camelCase")]
struct Coordinate{
    group_id:String,
    artifact_id:String,
    version:String,
}

#[derive(Default,Deserialize)]
#[serde(default)]
struct Distribution{
    relocation:Option<Coordinate>,
}

#[derive(Default,Deserialize)]
#[serde(default)]
struct Management{
    dependencies:Dependencies,
}

#[derive(Default,Deserialize)]
#[serde(default)]
struct Dependencies{
    dependency:Vec<Dependency>,
}

#[derive(Clone,Default,Deserialize)]
#[serde(default)]
struct Exclusions{
    exclusion:Vec<Coordinate>,
}

#[derive(Clone,Default,Deserialize)]
#[serde(default,rename_all="camelCase")]
struct Dependency{
    group_id:String,
    artifact_id:String,
    version:String,
    #[serde(rename="type")]
    extension:String,
    classifier:String,
    scope:String,
    optional:String,
    exclusions:Exclusions,
}

#[derive(Debug,Clone)]
pub(super) struct Library{
    pub artifact:Artifact,
    pub exclusions:Vec<(String,String)>,
}

impl Library{
    pub fn new(artifact:Artifact)->Self{Self{artifact,exclusions:Vec::new()}}

    pub fn child(&self,other:&Self)->Option<Self>{
        if self.exclusions.iter().any(|(g,a)|(g=="*"||g==&other.artifact.group)&&(a=="*"||a==&other.artifact.name)){return None;}
        let mut child=other.clone();
        child.exclusions.extend(self.exclusions.iter().cloned());
        Some(child)
    }
}

#[derive(Default,Clone)]
pub(super) struct Model{
    properties:Properties,
    managed:HashMap<String,Managed>,
    pub dependencies:Vec<Library>,
}

#[derive(Clone,Default)]
struct Managed{
    version:Option<String>,
    scope:String,
}

fn runtime_scope(scope:&str)->bool{matches!(scope,""|"compile"|"runtime")}

fn resolve(input:&str,values:&Properties)->Result<String>{
    interpolate(input,values,false)
}

fn interpolate(input:&str,values:&Properties,defer_missing:bool)->Result<String>{
    let mut value=input.trim().to_owned();
    for _ in 0..32{
        if value.len()>4096{return Err(error("Maven property expansion is too large"));}
        let Some(start)=value.find("${")else{return Ok(value)};
        let end=value[start+2..].find('}').ok_or_else(||error("invalid Maven property"))?+start+2;
        let key=&value[start+2..end];
        let Some(replacement)=values.get(key)else{
            if defer_missing{return Ok(value);}
            return Err(error(format!("unresolved Maven property {key}")));
        };
        if replacement.len()>4096{return Err(error("Maven property expansion is too large"));}
        value.replace_range(start..=end,replacement);
    }
    Err(error("Maven property expansion limit reached"))
}

impl Dependency{
    fn key(&self,model:&Model)->Result<String>{
        let value=|s:&str|resolve(s,&model.properties);
        let mut extension=value(&self.extension)?;
        let mut classifier=value(&self.classifier)?;
        match extension.as_str(){
            ""|"bundle"|"maven-plugin"|"ejb"=>extension="jar".into(),
            "test-jar"=>{extension="jar".into();if classifier.is_empty(){classifier="tests".into();}},
            _=>{}
        }
        let group=value(&self.group_id)?;
        let name=value(&self.artifact_id)?;
        Ok(format!("{group}:{name}:{extension}:{classifier}"))
    }

    fn materialize(&self,model:&Model,key:&str)->Result<Library>{
        let value=|s:&str|resolve(s,&model.properties);
        let version=if self.version.trim().is_empty(){
            let managed=model.managed.get(key).and_then(|entry|entry.version.as_deref())
                .ok_or_else(||error(format!("no managed version for {key}")))?;
            value(managed)?
        }else{value(&self.version)?};
        let artifact=Artifact::parse(&format!("{key}:{version}"))?;
        let exclusions=self.exclusions.exclusion.iter().map(|x|Ok((value(&x.group_id)?,value(&x.artifact_id)?))).collect::<Result<Vec<_>>>()?;
        Ok(Library{artifact,exclusions})
    }
}

pub(super) fn parse_xml<T:serde::de::DeserializeOwned>(bytes:&[u8])->Result<T>{
    super::super::xml::scan(bytes,|_|Ok(())).map_err(|e|error(format!("invalid Maven XML: {e}")))?;
    quick_xml::de::from_reader(bytes).map_err(|e|error(format!("invalid Maven XML: {e}")))
}

impl Project{
    pub fn parse(bytes:&[u8])->Result<Self>{parse_xml(bytes)}

    pub fn relocation(&self,spec:&Artifact)->Result<Option<Artifact>>{
        let Some(target)=&self.distribution_management.relocation else{return Ok(None)};
        let mut next=spec.clone();
        for (field,value) in [(&mut next.group,&target.group_id),(&mut next.name,&target.artifact_id),(&mut next.version,&target.version)]{
            if !value.trim().is_empty(){*field=resolve(value,&self.properties)?;}
        }
        if next==*spec{return Ok(None);}
        Artifact::parse(&next.to_string()).map(Some)
    }

    pub fn parent(&self)->Result<Option<Artifact>>{
        self.parent.as_ref().map(|p|Artifact::parse(&format!("{}:{}:pom:{}",p.group_id,p.artifact_id,p.version))).transpose()
    }

    pub fn effective(self,spec:&Artifact,mut model:Model,mut import:impl FnMut(&Artifact)->Result<Model>)->Result<Model>{
        let props=&mut model.properties;
        props.extend(self.properties);
        let os=match std::env::consts::OS{"macos"=>"osx",other=>other};
        let arch=match std::env::consts::ARCH{"x86"=>"x86_32","aarch64"=>"aarch_64","arm"=>"arm_32",other=>other};
        props.entry("os.detected.name".into()).or_insert_with(||os.into());
        props.entry("os.detected.arch".into()).or_insert_with(||arch.into());
        props.entry("os.detected.classifier".into()).or_insert_with(||format!("{os}-{arch}"));
        for (key,value) in [("groupId",&spec.group),("artifactId",&spec.name),("version",&spec.version)]{
            for prefix in ["project","pom"]{props.insert(format!("{prefix}.{key}"),value.clone());}
        }
        if let Some(parent)=self.parent{
            for (key,value) in [("groupId",parent.group_id),("artifactId",parent.artifact_id),("version",parent.version)]{
                props.insert(format!("project.parent.{key}"),value.clone());
                props.insert(format!("parent.{key}"),value);
            }
        }
        let mut managed=Vec::new();
        for dep in self.dependency_management.dependencies.dependency{
            let scope=resolve(&dep.scope,&model.properties)?;
            if scope=="import"{
                let key=dep.key(&model)?;
                if dep.version.trim().is_empty()&&model.managed.get(&key).is_none_or(|entry|entry.version.is_none()){continue;}
                let bom=dep.materialize(&model,&key)?.artifact;
                for (key,value) in import(&bom)?.managed{model.managed.entry(key).or_insert(value);}
            }else if !dep.version.trim().is_empty()||!scope.is_empty(){
                managed.push((dep,scope));
            }
        }
        for (dep,scope) in managed{
            let key=dep.key(&model)?;
            let entry=model.managed.entry(key).or_default();
            if !scope.is_empty(){entry.scope=scope;}
            if !dep.version.trim().is_empty(){entry.version=Some(interpolate(&dep.version,&model.properties,true)?);}
        }
        if model.managed.len()>8192||model.properties.len()>8192{return Err(error("Maven metadata exceeds limit"));}
        let mut dependencies=Vec::new();
        for dep in self.dependencies.dependency{
            let scope=resolve(&dep.scope,&model.properties)?;
            if !runtime_scope(&scope)||resolve(&dep.optional,&model.properties)?.eq_ignore_ascii_case("true"){continue;}
            let key=dep.key(&model)?;
            if scope.is_empty()&&model.managed.get(&key).is_some_and(|entry|!runtime_scope(&entry.scope)){continue;}
            let lib=dep.materialize(&model,&key)?;
            if lib.exclusions.len()>512||dependencies.len()>=512{return Err(error("Maven dependency limit exceeded"));}
            dependencies.push(lib);
        }
        dependencies.extend(model.dependencies);
        if dependencies.len()>512{return Err(error("inherited Maven dependency limit exceeded"));}
        model.dependencies=dependencies;
        Ok(model)
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn resolves_properties_and_omits_indirect_test_and_optional_libraries(){
        let xml=br#"<project xmlns="http://maven.apache.org/POM/4.0.0">
        <properties><shared.version>3.2</shared.version></properties>
        <dependencyManagement><dependencies><dependency><groupId>group</groupId><artifactId>common</artifactId><version>${shared.version}</version></dependency></dependencies></dependencyManagement>
        <dependencies><dependency><groupId>group</groupId><artifactId>common</artifactId><scope>runtime</scope>
        <exclusions><exclusion><groupId>group</groupId><artifactId>old</artifactId></exclusion></exclusions></dependency>
        <dependency><scope>test</scope></dependency><dependency><optional>true</optional></dependency>
        <dependency><groupId>app</groupId><artifactId>tools</artifactId><version>${project.version}</version></dependency></dependencies></project>"#;
        let model=Project::parse(xml).unwrap().effective(&Artifact::parse("app:plugin:1").unwrap(),Model::default(),|_|unreachable!()).unwrap();
        assert_eq!(model.dependencies.len(),2);
        assert_eq!(model.dependencies[0].artifact.version,"3.2");
        assert_eq!(model.dependencies[1].artifact.version,"1");
        assert!(model.dependencies[0].child(&Library::new(Artifact::parse("group:old:2").unwrap())).is_none());
    }

    #[test]
    fn rejects_recursive_properties_and_dtd(){
        let cycle=Properties::from([("a".into(),"${a}".into())]);
        assert!(resolve("${a}",&cycle).is_err());
        assert!(Project::parse(b"<!DOCTYPE project><project/>").is_err());
    }
}
