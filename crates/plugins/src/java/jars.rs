mod output;
pub(super) use output::OUTPUT;
use std::sync::Arc;
use calcite_archive::zip::ZipArchive;
use crate::archive::{Archive,MAX_ENTRY,attributes};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use super::arg;

pub(super) const JAR_OUTPUT:&str="java/util/jar/JarOutputStream";
pub(super) const JAR_STREAM:&str="java/util/jar/JarInputStream";
pub(super) const ZIP_STREAM:&str="java/util/zip/ZipInputStream";
pub(super) const JAR: &str = "java/util/jar/JarFile";
pub(super) const ENTRY: &str = "java/util/jar/JarEntry";
const FILE_TIME:&str="java/nio/file/attribute/FileTime";
pub(super) const ZIP_ENTRY: &str = "java/util/zip/ZipEntry";
const MANIFEST: &str = "java/util/jar/Manifest";
pub(super) const ATTRIBUTE_NAME:&str="java/util/jar/Attributes$Name";
const ATTRS: &str = "java/util/jar/Attributes";

pub(super) fn zip_error(error:impl ToString)->Fault{
    Fault::new("java/util/zip/ZipException",error.to_string())
}

pub(super) fn attribute_name(name:&str)->Option<&'static str>{
    Some(match name{
        "MANIFEST_VERSION"=>"Manifest-Version",
        "SIGNATURE_VERSION"=>"Signature-Version",
        "CONTENT_TYPE"=>"Content-Type",
        "CLASS_PATH"=>"Class-Path",
        "MAIN_CLASS"=>"Main-Class",
        "SEALED"=>"Sealed",
        "EXTENSION_LIST"=>"Extension-List",
        "EXTENSION_NAME"=>"Extension-Name",
        "EXTENSION_INSTALLATION"=>"Extension-Installation",
        "IMPLEMENTATION_TITLE"=>"Implementation-Title",
        "IMPLEMENTATION_VERSION"=>"Implementation-Version",
        "IMPLEMENTATION_VENDOR"=>"Implementation-Vendor",
        "IMPLEMENTATION_VENDOR_ID"=>"Implementation-Vendor-Id",
        "IMPLEMENTATION_URL"=>"Implementation-URL",
        "SPECIFICATION_TITLE"=>"Specification-Title",
        "SPECIFICATION_VERSION"=>"Specification-Version",
        "SPECIFICATION_VENDOR"=>"Specification-Vendor",
        "MULTI_RELEASE"=>"Multi-Release",
        _=>return None,
    })
}

fn manifest_line(out:&mut Vec<u8>,line:&str){
    if let Some((&head,rest))=line.as_bytes().split_first(){
        out.push(head);
        let mut chunks=rest.chunks(71).peekable();
        while let Some(chunk)=chunks.next(){
            out.extend_from_slice(chunk);
            if chunks.peek().is_some(){out.extend_from_slice(b"\r\n ");}
        }
    }
    out.extend_from_slice(b"\r\n");
}

impl Execution<'_> {
    fn jar_manifest(&mut self,map:std::collections::HashMap<String,String>)->Result<Value>{
        let mut pairs=Vec::new();
        for (k,v) in map {pairs.push((self.string(k)?,self.string(v)?));}
        let values=self.allocate(ATTRS,Data::Map(pairs))?;
        let manifest=self.new_object(MANIFEST)?;
        self.put(manifest,"attributes",values)?;
        Ok(manifest)
    }

    fn manifest_section(&self,attributes:Value,main:bool,out:&mut Vec<u8>)->Result<()>{
        let mut pairs=Vec::new();
        if attributes!=Value::Null{
            for &(key,value) in self.pairs(attributes)?{pairs.push((self.text(key)?.to_owned(),self.text(value)?.to_owned()));}
        }
        let version=if main{
            let found=["Manifest-Version","Signature-Version"].into_iter()
                .find_map(|name|pairs.iter().find(|(key,_)|key.eq_ignore_ascii_case(name)).map(|(_,value)|(name,value)));
            let Some((name,value))=found else{out.extend_from_slice(b"\r\n");return Ok(());};
            manifest_line(out,&format!("{name}: {value}"));
            Some(name)
        }else{None};
        for (key,value) in &pairs{
            if version.is_some_and(|name|key.eq_ignore_ascii_case(name)){continue;}
            manifest_line(out,&format!("{key}: {value}"));
        }
        out.extend_from_slice(b"\r\n");
        Ok(())
    }

    fn manifest_entries(&mut self,manifest:Value)->Result<Value>{
        let entries=self.field(manifest,"entries");
        if entries!=Value::Null{return Ok(entries);}
        let entries=self.allocate("java/util/HashMap",Data::Map(Vec::new()))?;
        self.put(manifest,"entries",entries)?;
        Ok(entries)
    }

    pub(super) fn attach_archive(&mut self,object:Value,file:Value)->Result<()>{
        if self.archive_for(object).is_ok(){return Ok(());}
        let bytes=self.read_file(&self.input_path(file)?.0)?;
        let zip=ZipArchive::from_bytes(bytes).map_err(zip_error)?;
        self.store_zip(object,zip)
    }

    fn store_zip(&mut self,object:Value,zip:ZipArchive)->Result<()>{
        self.charge(zip.entries().len())?;
        let archive=self.allocate("java/util/zip/ZipFile$Source",Data::Archive(Arc::new(zip)))?;
        self.put(object,"source",archive)
    }

    pub(super) fn zip_source(&self,this:Value)->Option<Arc<ZipArchive>>{
        let archive=self.field(this,"source");
        if let Data::Archive(jar)=&self.object(archive).ok()?.data{Some(Arc::clone(jar))}else{None}
    }

    fn stream_archive(&self,this:Value)->Result<Arc<ZipArchive>>{
        self.zip_source(this).ok_or_else(||Fault::new("java/io/IOException","stream closed"))
    }

    pub(super) fn open_stream_entry(&mut self,this:Value)->Result<()>{
        let jar=self.stream_archive(this)?;
        let index=self.field(this,"index").int()? as usize;
        let item=jar.entries().get(index).ok_or_else(Fault::null)?;
        let bytes=jar.read_limited(item,MAX_ENTRY).map_err(|e|Fault::new("java/util/zip/ZipException",e))?;
        self.charge(bytes.len()/16)?;
        self.vm.heap.reserve(bytes.len())?;
        self.object_mut(this)?.data=Data::Bytes(bytes);
        self.put(this,"entryPending",false.into())
    }

    pub(super) fn archive_stream(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let value=match m.name{
            "<init>"=>{
                let bytes=self.remaining_bytes(arg(args,0)?)?;
                let zip=ZipArchive::from_bytes(bytes).map_err(zip_error)?;
                let mut index=-1;
                if m.class==JAR_STREAM {
                    if zip.entries().first().is_some_and(|e|e.name.eq_ignore_ascii_case("META-INF/")){index=0;}
                    if let Some(entry)=zip.entries().get((index+1) as usize)
                        && entry.name.eq_ignore_ascii_case("META-INF/MANIFEST.MF"){
                        let data=zip.read_limited(entry,MAX_ENTRY).map_err(Fault::invalid)?;
                        let manifest=self.jar_manifest(attributes(&data))?;
                        self.put(this,"manifest",manifest)?;
                        index+=1;
                    }
                }
                self.store_zip(this,zip)?;
                self.put(this,"index",Int(index))?;
                self.object_mut(this)?.data=Data::Bytes(Vec::new());
                Null
            }
            "getManifest"=>self.field(this,"manifest"),
            "getNextJarEntry"|"getNextEntry"|"closeEntry"|"close"=>{
                self.object_mut(this)?.data=Data::Bytes(Vec::new());
                self.put(this,"cursor",Int(0))?;
                self.put(this,"entryPending",false.into())?;
                if m.name=="close" {
                    self.put(this,"source",Null)?;
                    self.put(this,"closed",true.into())?;
                    Null
                }else if m.name=="closeEntry"{Null}else{
                    let jar=self.stream_archive(this)?;
                    let i=self.field(this,"index").int()?.saturating_add(1);
                    self.put(this,"index",Int(i))?;
                    if let Some(entry)=jar.entries().get(i as usize){
                        self.put(this,"entryPending",true.into())?;
                        self.archive_entry(this,entry.name.clone())?
                    }else{Null}
                }
            }
            "read"|"readAllBytes"|"skip"|"available"=>{
                if self.field(this,"closed").truth(){return Err(Fault::new("java/io/IOException","stream closed"));}
                if self.field(this,"entryPending").truth(){self.open_stream_entry(this)?;}
                self.read_stream(m,this,args)?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn archive_for(&self, value: Value) -> Result<&Archive> {
        let owner = self.object(value)?.owner;
        if self.field(value,"closed").truth() { return Err(Fault::new("java/lang/IllegalStateException","closed zip file")); }
        let path = std::path::absolute(super::uri::file_path_text(self.text(value)?))?;
        [owner,self.principal].into_iter().flat_map(|id|self.vm.classes.loaders[id].archives()).find(|archive| {
            std::path::absolute(&archive.path).ok().as_ref() == Some(&path)
        }).ok_or_else(|| Fault::new("java/io/FileNotFoundException","archive outside plugin class path"))
    }

    fn archive_entry(&mut self, archive: Value, name: String) -> Result<Value> {
        let class = if matches!(self.vm.heap.class(archive)?,JAR|JAR_STREAM) { ENTRY } else { ZIP_ENTRY };
        let entry = self.allocate(class, Data::Text(name))?;
        self.put(entry,"archive",archive)?;
        Ok(entry)
    }

    pub(super) fn jar_method(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args,0);
        let result = match (m.class,m.name) {
            (ENTRY | ZIP_ENTRY, "setTime")=>{self.put(this,"modified",first()?)?;Null}
            (ENTRY | ZIP_ENTRY, "getTime")=>match self.field(this,"modified"){Null=>Value::Long(-1),value=>value},
            (ENTRY|ZIP_ENTRY,"setTimeLocal")=>{
                let time=first()?;
                if time==Null{return Err(Fault::null());}
                self.put(this,"modified",self.field(time,"millis"))?;
                Null
            }
            (ENTRY|ZIP_ENTRY,"getTimeLocal")=>match self.field(this,"modified"){
                Value::Long(ms)=>self.date_value(super::time::LOCAL,ms)?,
                _=>Null,
            },
            (ENTRY|ZIP_ENTRY,"setLastModifiedTime"|"setLastAccessTime"|"setCreationTime")=>{
                let time=first()?;
                if time==Null{return Err(Fault::null());}
                self.put(this,&m.name[3..],time)?;
                if m.name=="setLastModifiedTime"{self.put(this,"modified",self.field(time,"millis"))?;}
                this
            }
            (ENTRY|ZIP_ENTRY,"getLastModifiedTime"|"getLastAccessTime"|"getCreationTime")=>{
                if m.name=="getLastModifiedTime"&&let Value::Long(ms)=self.field(this,"modified"){
                    self.date_value(FILE_TIME,ms)?
                }else{self.field(this,&m.name[3..])}
            }
            (ENTRY|ZIP_ENTRY,"setExtra"|"setMethod"|"setCrc"|"setSize"|"setCompressedSize"|"setComment")=>{
                let v=first()?;
                if match m.name{
                    "setMethod"=>!matches!(v.int()?,0|8),
                    "setCrc"=>!(0..=i64::from(u32::MAX)).contains(&v.long()?),
                    "setSize"=>v.long()?<0,
                    "setExtra" if v!=Null=>self.bytes(v)?.len()>65535,
                    _=>false
                }{return Err(Fault::new("java/lang/IllegalArgumentException","invalid zip entry metadata"));}
                self.put(this,&m.name[3..],v)?;
                Null
            }
            (ENTRY|ZIP_ENTRY,"getExtra"|"getComment")=>self.field(this,&m.name[3..]),
            (ENTRY|ZIP_ENTRY,"getCompressedSize"|"getCrc"|"getMethod")=>{
                let v=self.field(this,&m.name[3..]);
                if v!=Null{v}else if m.name=="getMethod"{Int(-1)}else{Value::Long(-1)}
            }
            (ENTRY | ZIP_ENTRY, "toString") => self.string(self.text(this)?.to_owned())?,
            (ENTRY | ZIP_ENTRY, "isDirectory") => self.text(this)?.ends_with('/').into(),
            (ENTRY | ZIP_ENTRY, "getSize") => {
                let file=self.field(this,"archive");
                if file==Null{return Ok(Some(match self.field(this,"Size"){Null=>Value::Long(-1),v=>v}));}
                if let Ok(jar)=self.stream_archive(file){
                    let entry=jar.entry(self.text(this)?).ok_or_else(Fault::null)?;
                    return Ok(Some(Value::Long(jar.read_limited(entry,MAX_ENTRY).map_err(Fault::invalid)?.len() as i64)));
                }
                let archive = self.archive_for(file)?;
                let entry = archive.read(self.text(this)?).map_err(Fault::invalid)?;
                Value::Long(entry.map_or(-1,|data|data.len() as i64))
            }
            (MANIFEST, "<init>") if m.descriptor=="(Ljava/io/InputStream;)V"=>{
                let bytes=self.remaining_bytes(first()?)?;
                let manifest=self.jar_manifest(attributes(&bytes))?;
                self.put(this,"attributes",self.field(manifest,"attributes"))?;
                Null
            }
            (MANIFEST,"<init>") if m.descriptor=="()V"=>{
                let attributes=self.allocate(ATTRS,Data::Map(Vec::new()))?;
                self.put(this,"attributes",attributes)?;
                Null
            }
            (MANIFEST, "getMainAttributes") => self.field(this,"attributes"),
            (MANIFEST,"getEntries")=>self.manifest_entries(this)?,
            (MANIFEST,"getAttributes")=>{
                let entries=self.manifest_entries(this)?;
                self.library(Member::new("java/util/HashMap","get","(Ljava/lang/Object;)Ljava/lang/Object;"),entries,args)?.unwrap_or(Null)
            }
            (MANIFEST,"write")=>{
                let stream=first()?;
                if stream==Null{return Err(Fault::null());}
                let mut out=Vec::new();
                self.manifest_section(self.field(this,"attributes"),true,&mut out)?;
                let entries=self.field(this,"entries");
                if entries!=Null{
                    let sections=self.pairs(entries)?.to_vec();
                    self.charge(sections.len())?;
                    for (name,attributes) in sections{
                        manifest_line(&mut out,&format!("Name: {}",self.text(name)?));
                        self.manifest_section(attributes,false,&mut out)?;
                    }
                }
                let bytes=self.allocate("[B",Data::Bytes(out))?;
                self.virtual_call(stream,"write","([B)V",&[bytes])?;
                Null
            }
            (ATTRS,"<init>")=>{
                let pairs=if m.descriptor=="(Ljava/util/jar/Attributes;)V"{self.pairs(first()?)?.to_vec()}else{Vec::new()};
                self.object_mut(this)?.data=Data::Map(pairs);
                Null
            }
            (ATTRS,"putValue"|"put")=>{
                let key=self.text(first()?)?.to_ascii_lowercase();
                let key=self.string(key)?;
                return self.library(Member::new("java/util/HashMap","put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"),this,&[key,arg(args,1)?]);
            }
            (ATTRIBUTE_NAME,"<init>")=>{
                let name=self.text(first()?)?;
                if !(1..=70).contains(&name.len())||!name.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_')){
                    return Err(Fault::new("java/lang/IllegalArgumentException",name.to_owned()));
                }
                self.object_mut(this)?.data=Data::Text(name.to_owned());
                Null
            }
            (ATTRS, "getValue") | (ATTRS,"get") if self.text(first()?).is_ok() => {
                let name = self.text(first()?)?;
                self.pairs(this)?.iter().find(|(key,_)|self.text(*key).is_ok_and(|key|key.eq_ignore_ascii_case(name))).map_or(Null,|(_,v)|*v)
            }
            (ATTRS,_)=>return self.library(Member::new("java/util/HashMap",m.name,m.descriptor),this,args),
            (_, "<init>") => {
                let name = self.text(first()?)?.to_owned();
                self.object_mut(this)?.data = Data::Text(name);
                if !matches!(m.class, ENTRY | ZIP_ENTRY) { self.attach_archive(this,first()?)?; }
                Null
            }
            (_, "getName") => self.string(self.text(this)?.to_owned())?,
            (_, "size") => Int(if let Some(zip)=self.zip_source(this){zip.entries().len()}else{self.archive_for(this)?.names().len()} as i32),
            (_, "close") => { self.put(this,"source",Null)?; self.put(this,"closed",true.into())?; Null }
            (_, "getManifest") => {
                if let Some(zip)=self.zip_source(this){
                    return if let Some(entry)=zip.entry("META-INF/MANIFEST.MF"){
                        let bytes=zip.read_limited(entry,MAX_ENTRY).map_err(zip_error)?;
                        self.jar_manifest(attributes(&bytes)).map(Some)
                    }else{Ok(Some(Null))};
                }
                let archive=self.archive_for(this)?;
                if archive.has("META-INF/MANIFEST.MF"){self.jar_manifest(archive.attributes.clone())?}else{Null}
            }
            (_, "getJarEntry" | "getEntry") => {
                let name = self.text(first()?)?;
                let found=if let Some(zip)=self.zip_source(this){zip.entry(name).is_some()}else{self.archive_for(this)?.has(name)};
                if found { self.archive_entry(this,name.into())? } else { Null }
            }
            (_, "getInputStream") => {
                let name = self.text(first()?)?;
                let bytes=if let Some(zip)=self.zip_source(this){
                    zip.entry(name).map(|entry|zip.read_limited(entry,MAX_ENTRY).map_err(zip_error)).transpose()?
                }else{self.archive_for(this)?.read(name).map_err(|e|Fault::new("java/io/IOException",e))?};
                if let Some(data) = bytes { self.allocate("java/io/ByteArrayInputStream",Data::Bytes(data))? } else { Null }
            }
            (_, "entries" | "stream" | "versionedStream") => {
                let entries: Vec<_>=if let Some(zip)=self.zip_source(this){
                    zip.entries().iter().map(|e|e.name.clone()).collect()
                }else{self.archive_for(this)?.names().into_iter().map(str::to_owned).collect()};
                self.charge(entries.len())?;
                let mut list = Vec::with_capacity(entries.len());
                for entry in entries { list.push(self.archive_entry(this,entry)?); }
                if m.name == "entries" {
                    self.enumeration(list)?
                } else { self.value_stream(super::streams::STREAM,list)? }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
