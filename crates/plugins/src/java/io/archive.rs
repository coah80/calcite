use std::collections::BTreeSet;
use std::path::{Path,PathBuf};
use std::sync::Arc;

use calcite_archive::zip::ZipArchive;

use super::{Data,Execution,Fault,Member,Result,Value,PATH,FILES,arg,normalized,path_string,append_path};
use crate::archive::MAX_ENTRY;

const FILE_SYSTEM:&str="java/nio/file/FileSystem";
const FILE_SYSTEMS:&str="java/nio/file/FileSystems";
pub(super) const PROVIDER:&str="archiveFileSystem";

fn closed()->Fault{Fault::new("java/nio/file/ClosedFileSystemException","closed file system")}
fn missing(name:&str)->Fault{Fault::new("java/nio/file/NoSuchFileException",name)}

fn entry_name(path:&str)->String{
    let path = normalized(&Path::new("/").join(path));
    let name = path.to_string_lossy();
    let name = name.trim_start_matches(std::path::is_separator);
    if cfg!(windows) { name.replace('\\', "/") } else { name.to_owned() }
}

fn children<'a>(paths:impl Iterator<Item=&'a str>,root:&str,depth:usize)->Result<BTreeSet<PathBuf>>{
    let mut entries=BTreeSet::new();
    let mut size=0usize;
    let prefix=if root.is_empty(){String::new()}else{format!("{root}/")};
    for name in paths{
        let Some(relative)=name.strip_prefix(&prefix) else{continue;};
        if relative.contains(['\\','\0'])||relative.split('/').any(|part|matches!(part,"."|"..")){continue;}
        let mut part=PathBuf::new();
        for element in relative.split('/').take(depth.min(256)){
            if element.is_empty(){break;}
            part.push(element);
            if entries.insert(part.clone()){
                size=size.saturating_add(part.as_os_str().len());
                if entries.len()>65536||size>8<<20{return Err(Fault::invalid("archive directory too large"));}
            }
        }
    }
    Ok(entries)
}

impl Execution<'_>{
    fn archive_location(&mut self,source:Value)->Result<(PathBuf,Option<PathBuf>)>{
        let uri=self.text(source)?.strip_prefix("jar:").ok_or_else(||Fault::new("java/nio/file/ProviderNotFoundException","expected jar URI"))?;
        let (url,entry)=uri.split_once("!/").map_or((uri,None),|(url,path)|(url,Some(PathBuf::from("/").join(percent_encoding::percent_decode_str(path).decode_utf8_lossy().as_ref()))));
        let origin=self.allocate("java/net/URI",Data::Text(url.to_owned()))?;
        Ok((normalized(&self.local_path(origin)?),entry))
    }

    fn archive_system(&mut self,source:Value)->Result<Value>{
        let registered=self.vm.heap.class(source)?=="java/net/URI";
        let path=if registered{self.archive_location(source)?.0}else{self.local_path(source)?};
        let key=(self.principal,path.clone());
        if registered&&self.vm.heap.archive_systems.contains_key(&key){
            return Err(Fault::new("java/nio/file/FileSystemAlreadyExistsException",path_string(&path)));
        }
        let file=self.path_object(PATH,&path)?;
        let system=self.path_object(FILE_SYSTEM,&path)?;
        self.attach_archive(system,file)?;
        self.put(system,"archiveFile",file)?;
        self.put(system,PROVIDER,system)?;
        if registered{self.vm.heap.archive_systems.insert(key,system);}
        Ok(system)
    }

    fn archive_contents(&self,system:Value)->Result<Option<Arc<ZipArchive>>>{
        if self.field(system,"closed").truth(){return Err(closed());}
        Ok(self.zip_source(system))
    }

    fn archive_kind(&self,system:Value,name:&str)->Result<Option<bool>>{
        let contents=self.archive_contents(system)?;
        if name.is_empty(){return Ok(Some(true));}
        let prefix=format!("{name}/");
        if let Some(zip)=contents{
            if let Some(item)=zip.entry(name){return Ok(Some(item.is_directory()));}
            return Ok(zip.entries().iter().any(|e|e.name.starts_with(&prefix)).then_some(true));
        }
        let source=self.archive_for(system)?;
        if source.has(name){return Ok(Some(false));}
        Ok(source.contains_resource(name).then_some(true))
    }

    pub(super) fn archive_directory_flag(&self,system:Value,path:Value)->Result<bool>{
        let name=entry_name(self.text(path)?);
        self.archive_kind(system,&name)?.ok_or_else(||missing(&name))
    }

    pub(super) fn archive_path(&mut self,system:Value,path:&Path)->Result<Value>{
        let object=self.path_object(PATH,path)?;
        self.put(object,PROVIDER,system)?;
        Ok(object)
    }

    pub(super) fn archive_directory(&mut self,path:Value,walk:bool,depth:i32)->Result<Vec<Value>>{
        if depth<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative depth"));}
        let system=self.field(path,PROVIDER);
        let base=PathBuf::from(self.text(path)?);
        let root=entry_name(self.text(path)?);
        let directory=self.archive_kind(system,&root)?.ok_or_else(||missing(&root))?;
        let mut results=Vec::new();
        if walk{results.push(path);}
        else if !directory{return Err(Fault::new("java/nio/file/NotDirectoryException",root));}
        if !directory||depth==0{return Ok(results);}
        let entries=if let Some(zip)=self.archive_contents(system)?{
            children(zip.entries().iter().map(|item|item.name.as_str()),&root,depth as usize)?
        }else{children(self.archive_for(system)?.paths(),&root,depth as usize)?};
        self.charge(entries.len())?;
        for name in entries{results.push(self.archive_path(system,&base.join(name))?);}
        Ok(results)
    }

    pub(super) fn read_path(&mut self,path:Value)->Result<Vec<u8>>{
        let system=self.field(path,PROVIDER);
        if system==Value::Null{return self.read_file(&self.input_path(path)?.0)}
        let name=entry_name(self.text(path)?);
        let data=if let Some(zip)=self.archive_contents(system)?{
            let entry=zip.entry(&name).ok_or_else(||missing(&name))?;
            zip.read_limited(entry,MAX_ENTRY).map_err(|err|Fault::new("java/util/zip/ZipException",err))?
        }else{
            self.archive_for(system)?.read(&name).map_err(|e|Fault::new("java/io/IOException",e))?.ok_or_else(||missing(&name))?
        };
        self.charge(data.len()/64)?;
        Ok(data)
    }

    pub(super) fn archive_io(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if m.class==FILE_SYSTEMS&&m.name=="newFileSystem"{return self.archive_system(first()?).map(Some);}
        if matches!((m.class,m.name),(PATH,"of")|("java/nio/file/Paths","get")|(FILE_SYSTEMS,"getFileSystem"))
            &&m.descriptor.starts_with("(Ljava/net/URI;")&&self.text(first()?)?.starts_with("jar:"){
            let (path,entry)=self.archive_location(first()?)?;
            let system=self.vm.heap.archive_systems.get(&(self.principal,path)).copied()
                .ok_or_else(||Fault::new("java/nio/file/FileSystemNotFoundException","archive is not mounted"))?;
            if m.class==FILE_SYSTEMS{return Ok(Some(system));}
            let entry=entry.ok_or_else(||Fault::new("java/lang/IllegalArgumentException","expected archive entry"))?;
            return self.archive_path(system,&entry).map(Some);
        }
        let target=if m.class==FILES{first()?}else{this};
        let system=self.field(target,PROVIDER);
        if system==Null{return Ok(None);}
        let value=match (m.class,m.name){
            (FILE_SYSTEM,"close")=>{
                self.put(this,"closed",true.into())?;
                self.vm.heap.archive_systems.retain(|_,value|*value!=this);
                self.put(this,"source",Null)?;
                Null
            }
            (FILE_SYSTEM,"isOpen")=>(!self.field(this,"closed").truth()).into(),
            (FILE_SYSTEM,"isReadOnly")=>true.into(),
            (FILE_SYSTEM,"getPath")=>{
                let mut path=PathBuf::from(self.text(first()?)?);
                if let Some(&more)=args.get(1){
                    for &item in self.vm.heap.values(more)?.iter(){append_path(&mut path,self.text(item)?);}
                }
                self.archive_path(system,&path)?
            }
            (FILE_SYSTEM,"getRootDirectories")=>{
                let root=self.archive_path(system,Path::new("/"))?;
                self.list(vec![root])?
            }
            (PATH,"getFileSystem")=>system,
            (PATH,"toFile")=>return Err(Fault::new("java/lang/UnsupportedOperationException","archive path")),
            (PATH,"toAbsolutePath"|"toRealPath"|"toUri")=>{
                let name=entry_name(self.text(this)?);
                if m.name=="toRealPath"&&self.archive_kind(system,&name)?.is_none(){return Err(missing(&name));}
                let path=Path::new("/").join(name);
                if m.name=="toUri"{
                    let file=super::super::uri::file_url(&std::path::absolute(self.text(system)?)?)?;
                    let uri=super::super::uri::file_url(&path)?;
                    self.allocate("java/net/URI",Data::Text(format!("jar:{file}!{}",uri.trim_start_matches("file:"))))?
                }else{self.archive_path(system,&path)?}
            }
            (FILES,"exists"|"notExists"|"isDirectory"|"isRegularFile"|"isReadable"|"isWritable"|"isSymbolicLink")=>{
                let what=self.archive_kind(system,&entry_name(self.text(target)?))?;
                match m.name{
                    "exists"|"isReadable"=>what.is_some(),
                    "notExists"=>what.is_none(),
                    "isDirectory"=>what==Some(true),
                    "isRegularFile"=>what==Some(false),
                    _=>false,
                }.into()
            }
            (FILES,"size")=>Value::Long(self.read_path(target)?.len() as i64),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn directory_walk_includes_implicit_folders_once(){
        let names=["a/b/test.txt","a/c","a/b/other","a/../escape","ab/b","a/b/","a/./c","a/d\\e","a/e\0q"];
        let result=children(names.into_iter(),"a",1).unwrap();
        assert_eq!(result,BTreeSet::from([PathBuf::from("b"),PathBuf::from("c")]));
        let result=children(names.into_iter(),"a",2).unwrap();
        assert_eq!(result.len(),4);
        assert_eq!(entry_name("../../a/./c"),"a/c");
    }
}
