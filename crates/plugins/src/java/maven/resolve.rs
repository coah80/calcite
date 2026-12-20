use std::collections::{HashMap,HashSet,VecDeque};
use std::path::Path;
use std::io::Read;

use calcite_http::artifacts::{LIBRARIES,library_digest,verify};
use super::pom::{Project,Model,Library};
use super::{Artifact,CENTRAL,Execution,Result,error};

const MIRROR:&str="https://repo1.maven.org/maven2/";

fn repository(url:&str)->Result<String>{
    let base=url.trim_end_matches('/');
    let uri=base.parse::<ureq::http::Uri>().map_err(|_|error("invalid Maven repository URL"))?;
    if uri.scheme_str()!=Some("https")||uri.host().is_none()||base.contains(['?','#','@','\\'])||base.len()>2048{
        return Err(error("invalid Maven repository URL"));
    }
    Ok(calcite_http::artifacts::canonical_maven(&format!("{base}/")).into_owned())
}

fn pinned_dependencies(url:&str)->Result<Option<Vec<Artifact>>>{
    let Some(fields)=LIBRARIES.lines().map(str::split_ascii_whitespace).find(|row|row.clone().nth(2)==Some(url))else{return Ok(None)};
    fields.skip(4).map(|name|{
        let url=LIBRARIES.lines().map(str::split_ascii_whitespace).find(|row|row.clone().next()==Some(name))
            .and_then(|mut row|row.nth(2)).ok_or_else(||error("unknown transitive library"))?;
        Artifact::from_url(url)
    }).collect::<Result<Vec<_>>>().map(Some)
}

struct Repositories(Vec<String>);

struct Models{
    remaining:usize,
    resolved:HashMap<String,Model>,
}

impl Repositories{
    fn model(&self,exec:&mut Execution<'_>,spec:&Artifact,depth:usize,models:&mut Models)->Result<Model>{
        let key=spec.to_string();
        if let Some(model)=models.resolved.get(&key){return Ok(model.clone());}
        if depth>16||models.remaining==0{return Err(error("Maven project inheritance limit exceeded"));}
        models.remaining-=1;
        let Some((path,_))=self.fetch(exec,&spec.pom())? else{
            if depth==0{return Ok(Model::default());}
            return Err(error(format!("cannot find parent POM for {spec}")));
        };
        let project=Project::parse(&exec.read_file(&path)?)?;
        let parent=if let Some(parent)=project.parent()?{
            self.model(exec,&parent,depth+1,models)?
        }else{Model::default()};
        let model=project.effective(spec,parent,|bom|self.model(exec,bom,depth+1,models))?;
        models.resolved.insert(key,model.clone());
        Ok(model)
    }

    fn download_mirrored(exec:&mut Execution<'_>,url:&str)->Result<Option<Vec<u8>>>{
        match exec.download_library(url){
            Err(failure) if let Some(path)=url.strip_prefix(CENTRAL)=>exec.download_library(&format!("{MIRROR}{path}")).map_err(|_|failure),
            result=>result,
        }
    }

    fn download(exec:&mut Execution<'_>,base:&str,spec:&Artifact,url:&str)->Result<Option<Vec<u8>>>{
        let result=Self::download_mirrored(exec,url)?;
        if !spec.version.ends_with("-SNAPSHOT")||result.is_some(){return Ok(result);}
        let directory=url.rsplit_once('/').ok_or_else(||error("invalid Maven artifact URL"))?.0;
        let Some(metadata)=Self::download_mirrored(exec,&format!("{directory}/maven-metadata.xml"))? else{return Ok(None)};
        let Some(relative)=spec.snapshot_path(&metadata)? else{return Ok(None)};
        Self::download_mirrored(exec,&format!("{base}{relative}"))
    }

    fn fetch(&self,exec:&mut Execution<'_>,spec:&Artifact)->Result<Option<(std::path::PathBuf,String)>>{
        let relative=spec.relative();
        let path=exec.private_path(exec.owner,&exec.vm.plugins[exec.owner].data_dir.join(".libraries").join(&relative))?;
        let pinned=library_digest(&format!("{CENTRAL}{relative}"));
        let mut failure=None;
        for base in &self.0{
            let url=format!("{base}{relative}");
            let digest=library_digest(&url).or(pinned);
            if path.is_file()&&match digest{
                Some(hash)=>verify(std::fs::File::open(&path)?.take(16*1024*1024+1),hash)?,
                None=>true,
            }{return Ok(Some((path,url)));}
            let bytes=match Self::download(exec,base,spec,&url){
                Ok(Some(bytes))=>bytes,
                Ok(None)=>continue,
                Err(err)=>{failure=Some(err);continue;}
            };
            if let Some(hash)=digest&&!verify(bytes.as_slice(),hash)?{
                return Err(error(format!("SHA-512 mismatch for {spec}")));
            }
            exec.write_file(&path,&bytes)?;
            return Ok(Some((path,url)));
        }
        if let Some(err)=failure{return Err(err);}
        Ok(None)
    }
}

impl Execution<'_>{
    pub(super) fn install_library(&mut self,path:&Path)->Result<()>{
        let loader=self.loader_object(self.owner)?;
        self.vm.classes.add_library(self.owner,path,loader)?;
        let url=self.archive_url(self.owner,path)?;
        let urls=self.field(loader,"urls");
        self.vm.heap.append_element(urls,url)
    }

    pub(super) fn resolve_artifacts(&mut self,dependencies:Vec<Artifact>,repositories:Vec<String>)->Result<()>{
        let repositories=repositories.iter().filter(|url|!url.starts_with("file:")).map(|url|repository(url)).collect::<Result<Vec<_>>>()?;
        self.walk_artifacts(dependencies,Repositories(repositories),true).map(drop)
    }

    pub(super) fn list_artifacts(&mut self,dependencies:Vec<Artifact>,repositories:&[String])->Result<Vec<(Artifact,String)>>{
        let named=repositories.iter().filter_map(|url|Some((repository(url).ok()?,url.clone()))).collect::<Vec<_>>();
        if named.is_empty(){return Err(error("no usable Maven repository"));}
        let found=self.walk_artifacts(dependencies,Repositories(named.iter().map(|(base,_)|base.clone()).collect()),false)?;
        Ok(found.into_iter().map(|(artifact,base)|{
            let url=named.iter().find(|(known,_)|*known==base).map_or(base,|(_,url)|url.clone());
            (artifact,url)
        }).collect())
    }

    fn walk_artifacts(&mut self,dependencies:Vec<Artifact>,repositories:Repositories,install:bool)->Result<Vec<(Artifact,String)>>{
        let mut queue=dependencies.into_iter().map(Library::new).collect::<VecDeque<_>>();
        let mut models=Models{remaining:256,resolved:HashMap::new()};
        let mut seen=HashSet::new();
        let mut found=Vec::new();
        'libraries: while let Some(mut lib)=queue.pop_front(){
            let mut relocations=HashSet::new();
            let url=loop{
                let spec=&lib.artifact;
                if !seen.insert(spec.key()){continue 'libraries;}
                if seen.len()>128{return Err(error("plugin library count exceeds 128"));}
                match (spec.group.as_str(),spec.name.as_str()){
                    ("org.xerial","sqlite-jdbc")|("org.spigotmc","spigot-api")|("org.bukkit","bukkit")|("io.papermc.paper","paper-api")=>continue 'libraries,
                    ("org.slf4j","slf4j-api")|("com.google.code.gson","gson")
                    |("net.kyori","adventure-api"|"adventure-key"|"adventure-text-minimessage"|"adventure-platform-bukkit"
                        |"adventure-text-serializer-gson"|"adventure-text-serializer-legacy"|"adventure-text-serializer-plain") if install=>continue 'libraries,
                    ("org.duckdb","duckdb_jdbc")=>{
                        self.log(crate::Log::Warn,&format!("{spec} needs a native DuckDB engine. Only Rust drivers are available. The plugin may select another database."));
                        continue 'libraries;
                    }
                    _=>{}
                }
                if spec.extension!="jar"{return Err(error(format!("unsupported library extension for {spec}")));}
                if install&&let Some((path,url))=repositories.fetch(self,spec)?{
                    self.install_library(&path)?;
                    break url;
                }
                let Some((pom,url))=repositories.fetch(self,&spec.pom())? else{return Err(error(format!("cannot resolve {spec}")))};
                let project=Project::parse(&self.read_file(&pom)?)?;
                let Some(artifact)=project.relocation(spec)? else{
                    if install{return Err(error(format!("cannot resolve {spec}")));}
                    break url;
                };
                relocations.insert(spec.clone());
                if relocations.len()>16||relocations.contains(&artifact){
                    return Err(error(format!("cyclic or excessive Maven relocation of {spec}")));
                }
                if artifact.key()==spec.key(){seen.remove(&spec.key());}
                lib.artifact=artifact;
            };
            let spec=&lib.artifact;
            if !install{
                let base=url.strip_suffix(&spec.pom().relative()).unwrap_or(&url).to_owned();
                found.push((spec.clone(),base));
            }
            let transitive=if let Some(pinned)=pinned_dependencies(&url)?{
                pinned.into_iter().map(Library::new).collect::<Vec<_>>()
            }else{
                repositories.model(self,spec,0,&mut models)?.dependencies
            };
            for child in transitive{
                if seen.contains(&child.artifact.key()){continue;}
                if let Some(child)=lib.child(&child){
                    if queue.len()>=512||child.exclusions.len()>512{return Err(error("Maven dependency graph exceeds limit"));}
                    queue.push_back(child);
                }
            }
        }
        Ok(found)
    }
}
