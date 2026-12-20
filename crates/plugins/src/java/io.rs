pub(crate) mod zlib;
pub(super) mod matcher;
mod attributes;
mod archive;
pub(crate) mod compression;
mod channels;
mod sequence;
mod watch;
mod walk;

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const MAX_FILE: usize = crate::archive::MAX_ENTRY;
pub(crate) const MAX_TRANSFER: usize = 64 << 20;
pub(crate) const MAX_DOWNLOAD: usize = 256 << 20;
const LINE_READER: &str = "java/io/LineNumberReader";
pub(super) const PATH_SEPARATOR:&str=if cfg!(windows){";"}else{":"};
const FILE: &str = "java/io/File";
const PATH: &str = "java/nio/file/Path";
const FILES: &str = "java/nio/file/Files";
const FILTER_OUTPUT: &str = "java/io/FilterOutputStream";
const FILE_STORE: &str = "java/nio/file/FileStore";
const BUKKIT_COMMANDS:&str="commands.yml";
const DEFAULT_COMMANDS:&[u8]=b"command-block-overrides: []\nignore-vanilla-permissions: false\naliases:\n  icanhasbukkit:\n  - version $1-\n";

fn create_file(path: impl AsRef<Path>) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

pub(super) fn create_directory(path: impl AsRef<Path>, recursive: bool) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

pub(crate) fn oversized_file() -> Fault {
    Fault::new("java/io/IOException", format!("plugin file exceeds {} MiB", MAX_DOWNLOAD >> 20))
}

fn denied() -> Fault {
    Fault::new("java/nio/file/AccessDeniedException", "path outside plugin data directory")
}

fn absolute(path:impl AsRef<Path>)->std::io::Result<PathBuf>{
    let path=path.as_ref();
    if path.as_os_str().is_empty(){std::env::current_dir()}else{std::path::absolute(path)}
}

fn lexical(path:impl AsRef<Path>)->std::io::Result<PathBuf>{
    absolute(path).map(|path|normalized(&path))
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn path_fault(error:std::io::Error,path:&Path)->Fault{
    let mut fault=Fault::from(error);
    if fault.class.starts_with("java/nio/file/"){fault.message=path_string(path);}
    fault
}

fn append_path(base: &mut PathBuf, child: &str) {
    if base.as_os_str().is_empty() {
        base.push(child);
    } else {
        let child = child.trim_start_matches(std::path::is_separator);
        if !child.is_empty() { base.push(child); }
    }
}

fn config_file(path:&Path)->bool{
    let Some(name)=path.to_str().filter(|_|path.components().count()==1)else{return false};
    let name=["~",".tmp",".bak",".old",".new"].iter().find_map(|suffix|name.strip_suffix(suffix)).unwrap_or(name);
    Path::new(name).extension().and_then(|s|s.to_str())
        .is_some_and(|s|matches!(s,"yml"|"yaml"|"json"|"json5"|"properties"|"toml"|"conf"|"txt"|"csv"))
}

const WORLD_ENTRIES:&[&str]=&["region","entities","poi","data","playerdata","players","advancements","stats","dimensions",
    "generated","level.dat","level.dat_old","session.lock","uid.dat","DIM-1","DIM1"];

fn plugin_entry(relative:&Path)->bool{
    matches!(relative.components().next(),Some(Component::Normal(name))
        if name.to_str().is_some_and(|name|!WORLD_ENTRIES.iter().any(|entry|name.eq_ignore_ascii_case(entry))))
}

fn world_relative<'a>(path:&'a Path,level:Option<&Path>,folder:&Path,name:&str)->Option<&'a Path>{
    let named=folder.with_file_name(name);
    if path==named&&path!=folder{return Some(Path::new(""));}
    for base in [Some(folder),Some(named.as_path()),level].into_iter().flatten(){
        if let Ok(relative)=path.strip_prefix(base)&&(relative.starts_with("datapacks")||config_file(relative)||plugin_entry(relative)){
            return Some(relative);
        }
    }
    None
}

fn seed_commands(path:&Path)->std::io::Result<()>{
    if path.exists(){return Ok(());}
    if let Some(parent)=path.parent(){create_directory(parent,true)?;}
    match create_file(path){
        Ok(mut file)=>file.write_all(DEFAULT_COMMANDS),
        Err(error) if error.kind()==ErrorKind::AlreadyExists=>Ok(()),
        Err(error)=>Err(error),
    }
}

fn move_children(source:&Path,target:&Path,kept:&std::ffi::OsStr)->std::io::Result<()>{
    create_directory(target,true)?;
    for entry in fs::read_dir(source)?{
        let name=entry?.file_name();
        if name!=kept{fs::rename(source.join(&name),target.join(&name))?;}
    }
    Ok(())
}

fn region_name(path:&Path)->bool{
    let Some(name)=path.file_name().and_then(|s|s.to_str())else{return false};
    let mut fields=name.split('.');
    fields.next()==Some("r")&&(0..2).all(|_|fields.next().is_some_and(|n|n.parse::<i32>().is_ok()))
        &&fields.next()==Some("mca")&&fields.next().is_none()
}

fn normalized(path:&Path)->PathBuf{
    let mut result=PathBuf::new();
    for component in path.components(){
        match component{
            Component::CurDir=>{}
            Component::ParentDir if result.file_name().is_some()=>{result.pop();}
            Component::ParentDir if result.has_root()=>{}
            _=>result.push(component.as_os_str()),
        }
    }
    result
}

pub(super) fn checked_path(root: &Path, path: &Path) -> Result<PathBuf> {
    resolve_path(root, path, false)
}

fn resolve_path(root: &Path, path: &Path, inspect_link: bool) -> Result<PathBuf> {
    let root = absolute(root)?;
    let path = lexical(path)?;
    let suffix = path.strip_prefix(&root).map_err(|_| denied())?;
    let mut current = root.parent().ok_or_else(denied)?.to_owned();
    for component in root.file_name().map(Component::Normal).into_iter().chain(suffix.components()) {
        let Component::Normal(name) = component else { return Err(denied()) };
        if name.as_encoded_bytes().contains(&b':') { return Err(denied()); }
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(meta) if inspect_link && current == path && meta.is_symlink() => {}
            Ok(meta) if meta.is_symlink() || !meta.is_dir() && !meta.is_file() => return Err(denied()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

impl crate::Plugins {
    pub(crate) fn clean_temporary_files(&mut self, owner: usize) {
        let plugin = &mut self.plugins[owner];
        for file in plugin.delete_on_exit.drain(..).rev() {
            if let Ok(path) = checked_path(&plugin.data_dir, &file) {
                if path.is_dir() { let _ = fs::remove_dir(path); }
                else { let _ = fs::remove_file(path); }
            }
        }
    }
}

impl Drop for crate::Plugins {
    fn drop(&mut self) {
        for owner in 0..self.plugins.len() { self.clean_temporary_files(owner); }
    }
}

impl Execution<'_> {
    pub(crate) fn private_path(&self, id: usize, path: &Path) -> Result<PathBuf> {
        checked_path(&self.vm.plugins[id].data_dir, path)
    }

    fn is_player_directory(&self,value:Value)->bool{
        self.server().is_ok_and(|game| {
            absolute(game.player_directory()).is_ok_and(|directory| {
                self.text(value).is_ok_and(|path| absolute(path).is_ok_and(|path| path == directory))
            })
        })
    }

    pub(crate) fn player_record(&self,value:Value)->Option<(u128,PathBuf)>{
        let dir=absolute(self.server().ok()?.player_directory()).ok()?;
        let path=absolute(self.text(value).ok()?).ok()?;
        if path.parent()!=Some(dir.as_path()){return None;}
        let file=path.file_name()?.to_str()?;
        let uuid=calcite_java_core::uuid::uuid_from_string(file.strip_suffix(".dat")?)?;
        let path=checked_path(&dir,&path).ok()?;
        path.is_file().then_some((uuid,path))
    }

    fn region_path(&self,path:&Path)->Option<PathBuf>{
        let server=self.server().ok()?;
        let root=absolute(server.world_directory()).ok()?;
        if !path.starts_with(root.join("dimensions")){return None;}
        for index in 0..self.loaded_world_count().ok()?{
            let region=absolute(server.world(index)?.folder).ok()?.join("region");
            if path==region||path.parent()==Some(&region)&&region_name(path){
                return checked_path(&root,path).ok();
            }
        }
        None
    }

    fn world_storage(&self,path:&Path)->Result<Option<PathBuf>>{
        let Some(server)=self.server.as_deref() else{return Ok(None)};
        let level=absolute(server.world_directory())?;
        if !path.starts_with(&level){return Ok(None);}
        for i in 0..server.world_count(){
            let Some(world)=server.world(i) else{continue};
            let folder=absolute(world.folder)?;
            if let Some(relative)=world_relative(path,(i==0).then_some(&level),&folder,&world.name){
                return Ok(Some(PathBuf::from(".worlds").join(format!("{:032x}",world.uid)).join(relative)));
            }
        }
        Ok(None)
    }

    pub(crate) fn input_path(&self,value:Value)->Result<(PathBuf,bool)>{
        if let Ok(path) = self.file_path(value) {
            return Ok((path, false));
        }
        let path=lexical(self.text(value)?)?;
        for (id,other) in self.vm.plugins.iter().enumerate(){
            if id!=self.principal&&path.starts_with(absolute(&other.data_dir)?){
                return Ok((checked_path(&other.data_dir,&path)?,true));
            }
        }
        if let Some(region)=self.region_path(&path){return Ok((region,true));}
        let jar = absolute(&self.vm.classes.loaders[self.principal].jar.path)?;
        if path == jar { return Ok((jar, true)); }
        Err(denied())
    }

    fn metadata_path(&self,value:Value)->Result<(PathBuf,bool)>{
        if let Ok(path)=self.input_path(value){return Ok(path);}
        let path=lexical(self.text(value)?)?;
        let data = absolute(&self.vm.plugins[self.principal].data_dir)?;
        if data.parent() == Some(&path) || data.parent().and_then(Path::parent) == Some(&path) {
            return Ok((checked_path(&path, &path)?, true));
        }
        if let Ok(server)=self.server(){
            let root=absolute(server.world_directory())?;
            if path==root||path.starts_with(root.join("dimensions"))&&(0..self.loaded_world_count()?).any(|i|server.world(i).is_some_and(|w|absolute(w.folder).is_ok_and(|folder|folder.starts_with(&path)))){
                return Ok((checked_path(&root,&path)?,true));
            }
        }
        if self.is_player_directory(value) {
            let dir = self.server()?.player_directory();
            return Ok((checked_path(&dir, &dir)?, true));
        }
        self.player_record(value).map(|(_, path)| (path, true)).ok_or_else(denied)
    }

    pub(crate) fn file_path(&self, value: Value) -> Result<PathBuf> {
        self.resolve_file_path(value, false)
    }

    fn storage_path(&self,value:Value)->PathBuf{
        let root=&self.vm.plugins[self.principal].data_dir;
        self.file_path(value).ok().filter(|p|p.exists()).or_else(||checked_path(root,root).ok()).unwrap_or_else(||PathBuf::from("."))
    }

    fn resolve_file_path(&self, value: Value, inspect_link: bool) -> Result<PathBuf> {
        if self.field(value,archive::PROVIDER)!=Value::Null{return Err(Fault::new("java/nio/file/ReadOnlyFileSystemException","archive paths are read-only"));}
        self.resolve_named_path(self.text(value)?, inspect_link)
    }

    pub(crate) fn writable_path(&self, path: &str) -> Result<PathBuf> {
        self.resolve_named_path(path, false)
    }

    fn addon_config(&self, path: &Path, root: &Path) -> bool {
        path.parent().and_then(Path::parent) == root.parent()
            && path.file_name().and_then(|s| s.to_str()).is_some_and(|file| {
                (file.starts_with("config-") || file.starts_with("messages-")) && config_file(Path::new(file))
            })
            && self.vm.plugins.iter().enumerate().any(|(id, dependency)| {
                id != self.principal && self.vm.requires_classpath(self.principal, id)
                    && absolute(&dependency.data_dir).is_ok_and(|dir| Some(dir.as_path()) == path.parent())
            })
    }

    fn resolve_named_path(&self, path: &str, inspect_link: bool) -> Result<PathBuf> {
        let checked_path = |root:&Path,path:&Path| resolve_path(root, path, inspect_link);
        let root = absolute(&self.vm.plugins[self.principal].data_dir)?;
        let path = lexical(path)?;
        if path.starts_with(&root) { return checked_path(&root, &path); }
        if self.addon_config(&path, &root) && let Some(file) = path.file_name() {
            return checked_path(&root, &root.join(file));
        }
        if self.owner!=self.principal && self.vm.joins_classpath(self.principal,self.owner,false) {
            let library=absolute(&self.vm.plugins[self.owner].data_dir)?;
            if path.starts_with(&library){return checked_path(&library,&path);}
        }
        for (id,addon) in self.vm.plugins.iter().enumerate(){
            if id==self.principal||!self.vm.requires_classpath(id,self.principal){continue;}
            let folder=absolute(&addon.data_dir)?;
            if path.starts_with(&folder){return checked_path(&folder,&path);}
        }
        let parent=root.parent().ok_or_else(denied)?;
        let plugin=&self.vm.plugins[self.principal];
        if let Some(relative)=self.world_storage(&path)?{
            return checked_path(&root,&root.join(relative));
        }
        if let Ok(config)=path.strip_prefix(parent.join("..").join("config")){
            return checked_path(&root,&root.join("config").join(config));
        }
        let server_root=std::env::current_dir()?;
        if !path.starts_with(parent)&&let Ok(relative)=path.strip_prefix(&server_root){
            if let Some(Component::Normal(name))=relative.components().next()
                && name.to_str().is_some_and(|s|s.eq_ignore_ascii_case(&plugin.info.name)) {
                return checked_path(&root,&root.join(relative.strip_prefix(name).map_err(|_|denied())?));
            }
            if plugin.info.platform.proxy()||config_file(relative)||relative.starts_with(format!("{}-Data",plugin.info.name))
                ||["config","logs","crash-reports","debug"].iter().any(|folder|relative.starts_with(folder))
                ||self.new_root_entry(&server_root,relative)?{
                let target=checked_path(&root,&root.join(relative))?;
                if !plugin.info.platform.proxy()&&relative==Path::new(BUKKIT_COMMANDS){seed_commands(&target)?;}
                return Ok(target);
            }
        }
        let relative = path.strip_prefix(parent).map_err(|_| denied())?;
        let Some(Component::Normal(name)) = relative.components().next() else { return Err(denied()) };
        let name = name.to_str().ok_or_else(denied)?;
        if relative.components().count()==1&&relative.extension().is_some_and(|ext|ext=="jar")
            && !self.vm.classes.loaders.iter().any(|loader|absolute(&loader.jar.path).is_ok_and(|jar|jar==path)){
            return checked_path(&root,&root.join(".updates").join(relative));
        }
        if plugin.info.platform.proxy()&&(name.eq_ignore_ascii_case(&plugin.info.name)
            ||plugin.info.metadata["name"].as_str().is_some_and(|display|name.eq_ignore_ascii_case(display))){
            return checked_path(&root,&root.join(relative.strip_prefix(name).map_err(|_|denied())?));
        }
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || self.vm.plugins.iter().enumerate().any(|(id,other)|id!=self.principal&&name.eq_ignore_ascii_case(&other.info.name)) {
            return Err(denied());
        }
        checked_path(&root, &root.join(".libraries").join(relative))
    }

    fn new_root_entry(&self,server_root:&Path,relative:&Path)->Result<bool>{
        let Some(Component::Normal(name))=relative.components().next() else{return Ok(false)};
        let folder=server_root.join(name);
        if let Some(server)=self.server.as_deref()&&absolute(server.world_directory())?.starts_with(&folder){return Ok(false);}
        match fs::symlink_metadata(&folder){
            Err(error) if error.kind()==ErrorKind::NotFound=>Ok(true),
            Err(error)=>Err(error.into()),
            Ok(_)=>Ok(false),
        }
    }

    pub(crate) fn read_file(&mut self, path: &Path) -> Result<Vec<u8>> {
        let mut input = Vec::new();
        File::open(path)?.take(MAX_DOWNLOAD as u64 + 1).read_to_end(&mut input)?;
        if input.len() > MAX_DOWNLOAD {
            return Err(oversized_file());
        }
        self.charge(64 + input.len() / 32)?;
        Ok(input)
    }

    pub(crate) fn write_file(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_DOWNLOAD {
            return Err(oversized_file());
        }
        self.charge_write(bytes.len())?;
        let parent = path.parent().ok_or_else(denied)?;
        create_directory(parent,true)?;
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|e| Fault::invalid(e.to_string()))?;
        let scratch = parent.join(format!(".calcite-{:016x}.tmp", u64::from_ne_bytes(nonce)));
        let mut file = create_file(&scratch)?;
        let written = file.write_all(bytes);
        drop(file);
        if let Err(e) = written.and_then(|_| fs::rename(&scratch, path)) {
            let _ = fs::remove_file(scratch);
            return Err(e.into());
        }
        Ok(())
    }

    pub(crate) fn bytes(&self, value: Value) -> Result<&[u8]> {
        match &self.object(value)?.data {
            Data::Bytes(bytes) => Ok(bytes),
            Data::Text(text) => Ok(text.as_bytes()),
            _ => Err(Fault::invalid("expected byte buffer")),
        }
    }

    pub(crate) fn remaining_bytes(&mut self, value: Value) -> Result<Vec<u8>> {
        let mut value=value;
        for _ in 0..64 {
            if !matches!(self.object(value)?.data,Data::Empty)||self.vm.heap.class(value)?=="java/security/DigestInputStream"{break;}
            let source=self.field(value,"in");
            if source==Value::Null{break;}
            value=source;
        }
        if self.vm.heap.class(value)?==sequence::SEQUENCE{return self.sequence_bytes(value);}
        let channel=self.field(value,"fileChannel");
        if channel!=Value::Null{return self.read_channel(channel,None,MAX_FILE);}
        if matches!(self.object(value)?.data,Data::Empty){
            let limit=if self.vm.heap.class(value)?=="java/security/DigestInputStream"{MAX_TRANSFER}else{MAX_FILE};
            let mut output=Vec::new();
            let buffer=self.allocate("[B",Data::Bytes(vec![0;8192]))?;
            loop{
                self.charge(16)?;
                let count=self.virtual_call(value,"read","([BII)I",&[buffer,Value::Int(0),Value::Int(8192)])?.int()?;
                if count== -1{break;}
                if !(1..=8192).contains(&count)||output.len()+count as usize>limit{
                    return Err(Fault::new("java/io/IOException","invalid or oversized plugin input stream"));
                }
                output.extend_from_slice(self.bytes(buffer)?.get(..count as usize).ok_or_else(||Fault::new("java/io/IOException","invalid buffer length"))?);
            }
            return Ok(output);
        }
        if matches!(self.object(value)?.data,Data::File(_)){return self.read_channel(value,None,MAX_FILE);}
        if self.field(value,"entryPending").truth(){self.open_stream_entry(value)?;}
        let cursor = self.field(value, "cursor").int().unwrap_or_default() as usize;
        let bytes=self.unread_slice(value,cursor)?.to_vec();
        self.advance_stream(value,cursor,bytes.len())?;
        Ok(bytes)
    }

    fn path_object(&mut self, class: &str, path: &Path) -> Result<Value> {
        self.allocate(class, Data::Text(path_string(path)))
    }

    pub(crate) fn stream(&mut self, class: &str, input: Vec<u8>) -> Result<Value> {
        self.allocate(class, Data::Bytes(input))
    }

    fn stream_target(&mut self,mut stream:Value,data:Option<&[u8]>)->Result<Value>{
        for _ in 0..64{
            if data.is_some()&&self.field(stream,"closed").truth(){return Err(Fault::new("java/io/IOException","stream closed"));}
            if let Some(bytes)=data&&self.field(stream,"digestEnabled").truth(){
                self.update_digest(self.field(stream,"digest"),bytes)?;
            }
            let next=self.field(stream,"destination");
            if next==Value::Null{return Ok(stream);}
            stream=next;
        }
        Err(Fault::new("java/io/IOException","too many nested output streams"))
    }

    fn console_output(&mut self, stream: Value, bytes: &[u8], flush: bool) -> Result<()> {
        let key = format!("line.{}", self.owner);
        let mut buffer = self.field(stream, &key);
        if buffer == Value::Null {
            if bytes.is_empty() { return Ok(()); }
            buffer = self.allocate("[B", Data::Bytes(Vec::new()))?;
            self.put(stream, &key, buffer)?;
        }
        for part in bytes.split_inclusive(|&byte| byte == b'\n') {
            self.stream_write(buffer, part)?;
            if part.ends_with(b"\n") { self.flush_console_line(buffer)?; }
        }
        if flush && !self.bytes(buffer)?.is_empty() { self.flush_console_line(buffer)?; }
        Ok(())
    }

    fn flush_console_line(&mut self, buffer: Value) -> Result<()> {
        let Data::Bytes(line) = &mut self.object_mut(buffer)?.data else { return Err(Fault::invalid("invalid console buffer")); };
        let bytes = std::mem::take(line);
        let text = String::from_utf8_lossy(&bytes);
        self.log(crate::Log::Info, text.trim_end_matches(['\r', '\n']));
        Ok(())
    }

    fn descriptor_stream(&mut self, descriptor: Value) -> Result<Value> {
        let name = self.text(descriptor)?.to_owned();
        if !matches!(name.as_str(), "out" | "err") {
            return Err(Fault::new("java/io/IOException", "file descriptor is not writable"));
        }
        self.named("java/io/PrintStream", &name)
    }

    pub(crate) fn stream_write(&mut self, stream: Value, bytes: &[u8]) -> Result<()> {
        let stream=self.stream_target(stream,Some(bytes))?;
        if self.vm.heap.class(stream)? == "java/io/PrintStream" && matches!(self.object(stream)?.data, Data::Text(_)) {
            return self.console_output(stream, bytes, false);
        }
        if matches!(self.vm.heap.class(stream)?,super::jars::OUTPUT|super::jars::JAR_OUTPUT){return self.zip_write(stream,bytes);}
        let socket=self.field(stream,"tcpSocket");
        if socket!=Value::Null{return self.socket_write(socket,bytes);}
        let string_buffer=self.field(stream,"stringBuffer");
        if string_buffer!=Value::Null{
            let text=self.string(String::from_utf8_lossy(bytes).into_owned())?;
            self.virtual_call(string_buffer,"append","(Ljava/lang/String;)Ljava/lang/StringBuffer;",&[text])?;
            return Ok(());
        }
        if let Data::Compressor(compressor)=&self.object(stream)?.data{
            let output=compressor.write(bytes)?;
            return self.compressed_output(stream,&output);
        }
        let buffer=self.field(stream,"bufferTarget");
        if buffer!=Value::Null{return self.write_packet_bytes(buffer,bytes);}
        if matches!(self.object(stream)?.data,Data::File(_)){return self.write_channel(stream,None,bytes);}
        if !matches!(self.object(stream)?.data,Data::Bytes(_)){
            self.charge(bytes.len())?;
            if self.is_instance(stream,"java/io/Writer")?{
                let chars=String::from_utf8_lossy(bytes).encode_utf16().map(|c|Value::Int(i32::from(c))).collect::<Vec<_>>();
                let count=Value::Int(chars.len() as i32);
                let buf=self.allocate("[C",Data::Values(chars))?;
                self.override_call(stream,"write","([CII)V",&[buf,Value::Int(0),count])?.ok_or_else(||Fault::invalid("expected character writer"))?;
                return Ok(());
            }
            let data=self.allocate("[B",Data::Bytes(bytes.to_vec()))?;
            if self.override_call(stream,"write","([BII)V",&[data,Value::Int(0),Value::Int(bytes.len() as i32)])?.is_none(){
                for &byte in bytes{
                    self.override_call(stream,"write","(I)V",&[Value::Int(byte.into())])?.ok_or_else(||Fault::invalid("expected output stream"))?;
                }
            }
            return Ok(());
        }
        self.vm.heap.reserve(bytes.len())?;
        let Data::Bytes(out) = &mut self.object_mut(stream)?.data else { return Err(Fault::invalid("expected output stream")); };
        if out.len() + bytes.len() > MAX_FILE { return Err(Fault::new("java/io/IOException", "output exceeds 32 MiB")); }
        out.extend_from_slice(bytes);
        self.put(stream, "dirty", true.into())
    }

    pub(super) fn stream_flush(&mut self, stream: Value) -> Result<()> {
        let stream=self.stream_target(stream,None)?;
        if self.vm.heap.class(stream)? == "java/io/PrintStream" && matches!(self.object(stream)?.data, Data::Text(_)) {
            return self.console_output(stream, &[], true);
        }
        if let Data::Compressor(_)=&self.object(stream)?.data{
            self.finish_compression(stream,"flush")?;
            return Ok(());
        }
        let file = self.field(stream, "file");
        if file != Value::Null && self.field(stream, "dirty").truth() {
            let data = self.bytes(stream)?.to_vec();
            let path = self.file_path(file)?;
            self.write_file(&path, &data)?;
            self.put(stream, "dirty", false.into())?;
        }
        Ok(())
    }

    fn directory_entries(&mut self, directory:Value, max_depth: i32, walking: bool, class: &str) -> Result<Vec<Value>> {
        if max_depth < 0 { return Err(Fault::new("java/lang/IllegalArgumentException", "negative depth")); }
        if self.field(directory,archive::PROVIDER)!=Value::Null{return self.archive_directory(directory,walking,max_depth);}
        let region=self.region_path(&absolute(self.text(directory)?)?);
        let root=if let Some(path)=&region{path.clone()}else{self.input_path(directory)?.0};
        let base=PathBuf::from(self.text(directory)?);
        let mut pending = vec![(root.clone(), 0)];
        let mut items = Vec::new();
        while let Some((path, depth)) = pending.pop() {
            self.charge(128)?;
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_symlink() { continue; }
            if walking || depth > 0 {
                let name=if class=="java/lang/String"{PathBuf::from(path.file_name().unwrap_or_default())}
                    else if depth==0{base.clone()}
                    else{base.join(path.strip_prefix(&root).map_err(|_|denied())?)};
                items.push(self.path_object(class, &name)?);
            }
            if meta.is_dir() && depth < max_depth {
                for entry in fs::read_dir(&path)? {
                    if pending.len() + items.len() >= 16_384 { return Err(Fault::invalid("directory listing too large")); }
                    let path=entry?.path();
                    if region.is_none()||region_name(&path)&&depth==0{pending.push((path,depth+1));}
                }
            }
        }
        Ok(items)
    }

    pub(super) fn io(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        if matches!(m.class,"java/io/InputStream"|"java/io/BufferedInputStream"|"java/io/FilterInputStream"|"java/io/OutputStream"|"java/io/Closeable"|"java/lang/AutoCloseable")
            && self.field(this,"tcpSocket")!=Null && m.name!="write" {
            return self.socket_stream(m,self.field(this,"tcpSocket"),args);
        }
        if matches!(m.name,"close"|"finish"|"flush")&&self.vm.heap.class(this).is_ok_and(compression::native){
            self.finish_compression(this,m.name)?;
            return Ok(Some(Null));
        }
        if self.vm.heap.class(this).ok()==Some("java/security/DigestInputStream") {
            if m.name=="readAllBytes"{
                let bytes=self.remaining_bytes(this)?;
                return self.allocate("[B",Data::Bytes(bytes)).map(Some);
            }
            if matches!(m.name,"read"|"available"|"mark"|"markSupported"|"reset"|"skip"|"close"){
                let result=self.virtual_call(self.field(this,"in"),m.name,m.descriptor,args)?;
                if m.name=="read"&&self.field(this,"digestEnabled").truth()&&result.int()?>=0{
                    let bytes=if args.is_empty(){vec![result.int()? as u8]}else{
                        let start=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
                        let end=start.saturating_add(result.int()? as usize);
                        self.bytes(args[0])?.get(start..end).ok_or_else(index_error)?.to_vec()
                    };
                    self.update_digest(self.field(this,"digest"),&bytes)?;
                }
                return Ok(Some(result));
            }
        }
        if matches!(m.class,"java/io/Reader"|"java/io/InputStream")&&matches!(m.name,"read"|"ready"|"available"|"mark"|"markSupported"|"reset"|"skip"|"close"){
            let input=self.field(this,"in");
            if input!=Null{return self.virtual_call(input,m.name,m.descriptor,args).map(Some);}
        }
        if !matches!(m.class, "java/io/PrintWriter" | "java/io/PrintStream") || m.name=="<init>" {
            return self.io_operation(m,this,args);
        }
        match m.name{
            "setError"|"clearError"=>{
                self.put(this,"trouble",(m.name=="setError").into())?;
                return Ok(Some(Null));
            }
            "checkError"=>{
                if !self.field(this,"closed").truth(){
                    self.virtual_call(this,"flush","()V",&[])?;
                    let target=self.field(this,"destination");
                    if matches!(self.vm.heap.class(target).ok(), Some("java/io/PrintWriter" | "java/io/PrintStream")) {
                        return self.virtual_call(target,"checkError","()Z",&[]).map(Some);
                    }
                }
                return Ok(Some(self.field(this,"trouble").truth().into()));
            }
            _=>()
        }
        let result=self.io_operation(m,this,args).and_then(|value|{
            if matches!(m.name,"println"|"printf"|"format")&&self.field(this,"autoFlush").truth(){
                self.virtual_call(this,"flush","()V",&[])?;
            }
            Ok(value)
        });
        match result{
            Err(error) if self.vm.classes.is_a(self.owner,&error.class,"java/io/IOException")?=>{
                self.put(this,"trouble",true.into())?;
                Ok(Some(if m.result()=="V"{Null}else{this}))
            }
            other=>other
        }
    }

    fn io_operation(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        if (m.class==sequence::SEQUENCE||self.vm.heap.class(this).ok()==Some(sequence::SEQUENCE))&&let Some(value)=self.sequence_io(m,this,args)?{return Ok(Some(value));}
        if m.class.starts_with("java/nio/file/")&&let Some(value)=self.archive_io(m,this,args)?{return Ok(Some(value));}
        let target = || if m.class == FILES { first() } else { Ok(this) };
        let result = match (m.class, m.name) {
            (FILES,"walkFileTree")|(walk::SIMPLE,_)=>return self.walk_files(m,args),
            ("java/nio/file/FileSystem","newWatchService") | (FILES,"newDirectoryStream") | (PATH,"register")
                | (watch::DIRECTORY | watch::SERVICE | watch::KEY | watch::EVENT | watch::KIND,_) =>
                return self.watch_api(m,this,args),
            (_, "close") if matches!(self.vm.heap.class(this).ok(),Some(watch::DIRECTORY | watch::SERVICE))=>
                return self.watch_api(Member::new(self.vm.heap.class(this)?.to_owned().as_str(),"close","()V"),this,args),
            (_,"close") if matches!(self.vm.heap.class(this).ok(),Some(channels::FILE_CHANNEL|channels::FILE_LOCK))=>
                return self.channels(Member::new(self.vm.heap.class(this)?.to_owned().as_str(),"close","()V"),this,args),
            ("java/io/FileInputStream"|"java/io/FileOutputStream","getChannel")=>self.file_stream_channel(this,m.class.ends_with("OutputStream"))?,
            (_,"close") if self.field(this,"fileChannel")!=Null=>{
                let channel=self.field(this,"fileChannel");
                self.virtual_call(channel,"close","()V",&[])?;
                self.put(this,"closed",true.into())?;
                Null
            }
            (FILES,"newByteChannel") => return self.channels(m,this,args),
            (ty,_) if ty.starts_with("java/nio/channels/")=>return self.channels(m,this,args),
            ("java/nio/file/FileSystems", "getDefault") | (PATH, "getFileSystem") =>
                self.named("java/nio/file/FileSystem","default")?,
            ("java/nio/file/FileSystem", "supportedFileAttributeViews") => {
                let basic = self.string("basic")?;
                self.set(vec![basic])?
            }
            ("java/nio/file/FileSystem","getPathMatcher")=>self.path_matcher(first()?)?,
            (matcher::MATCHER,"matches")=>self.matches_path(this,first()?)?,
            ("java/nio/file/FileSystem", "getSeparator") => self.string(std::path::MAIN_SEPARATOR_STR)?,
            ("java/nio/file/FileSystem", "isReadOnly") => false.into(),
            ("java/nio/file/FileSystem", "isOpen") => true.into(),
            (FILES, "getFileAttributeView" | "readAttributes" | "getLastModifiedTime" | "setLastModifiedTime" | "size" | "getPosixFilePermissions" | "setPosixFilePermissions")
                | (attributes::BASIC_VIEW, _)
                | (FILE_STORE, "supportsFileAttributeView")
                | ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/FileTime" | "java/nio/file/attribute/PosixFilePermissions",_) =>
                return self.file_attributes(m, this, args),
            (FILES, "getFileStore") => {
                let target=self.storage_path(first()?);
                self.allocate(FILE_STORE, Data::Text(path_string(&target)))?
            }
            (FILE_STORE, "getTotalSpace" | "getUsableSpace" | "getUnallocatedSpace")
            | (FILE, "getTotalSpace" | "getUsableSpace" | "getFreeSpace") => {
                #[cfg(unix)]
                let bytes = {
                    let path=if m.class==FILE{self.storage_path(this)}else{PathBuf::from(self.text(this)?)};
                    let probe = path.ancestors().find(|p| p.exists()).unwrap_or(Path::new("."));
                    let stats = rustix::fs::statvfs(probe).map_err(std::io::Error::from)?;
                    let frsize = stats.f_frsize as u64;
                    let blocks = match m.name {
                        "getTotalSpace" => stats.f_blocks as u64,
                        "getUsableSpace" => stats.f_bavail as u64,
                        _ => stats.f_bfree as u64,
                    };
                    blocks.saturating_mul(frsize).min(i64::MAX as u64) as i64
                };
                #[cfg(not(unix))]
                let bytes = 0i64;
                Value::Long(bytes)
            }
            (FILE_STORE, "name") => self.string("filesystem")?,
            (FILE_STORE, "type") => self.string("unix")?,
            (FILE_STORE, "isReadOnly") => false.into(),
            (FILE, "<init>") => {
                let mut path = if first()? == Null && args.len() > 1 { PathBuf::new() }
                    else { self.local_path(first()?)? };
                if let Some(&child) = args.get(1) {
                    if first()? != Null && path.as_os_str().is_empty() {
                        path.push(std::path::MAIN_SEPARATOR_STR);
                    }
                    append_path(&mut path,self.text(child)?);
                }
                self.object_mut(this)?.data = Data::Text(path_string(&path));
                Null
            }
            (PATH | "java/nio/file/Paths", "of" | "get") | ("java/nio/file/FileSystem", "getPath") => {
                let mut path = self.local_path(first()?)?;
                if let Some(&more) = args.get(1) {
                    for &item in self.vm.heap.values(more)?.iter(){ append_path(&mut path,self.text(item)?); }
                }
                self.path_object(PATH, &path)?
            }
            (PATH,"startsWith"|"endsWith")=>{
                let path=Path::new(self.text(this)?);
                let other=Path::new(self.text(first()?)?);
                if m.name=="startsWith"{path.starts_with(other).into()}else{path.ends_with(other).into()}
            }
            (PATH,"getName"|"getNameCount"|"getRoot"|"subpath"|"iterator")=>{
                let path=PathBuf::from(self.text(this)?);
                let mut parts:Vec<_>=path.components().filter(|part|!matches!(part,std::path::Component::RootDir|std::path::Component::Prefix(_)))
                    .map(|part|PathBuf::from(part.as_os_str())).collect();
                if path.as_os_str().is_empty(){parts.push(path.clone());}
                let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid name range");
                match m.name{
                    "getRoot"=>if path.is_absolute(){self.path_object(PATH,Path::new(std::path::MAIN_SEPARATOR_STR))?}else{Null},
                    "getNameCount"=>Int(parts.len() as i32),
                    "iterator"=>{
                        let values=parts.iter().map(|p|self.path_object(PATH,p)).collect::<Result<Vec<_>>>()?;
                        self.iterator_of(values)?
                    }
                    _=>{
                        let start=first()?.int()? as usize;
                        let end=if m.name=="getName"{start.saturating_add(1)}else{arg(args,1)?.int()? as usize};
                        if start>=end{return Err(invalid());}
                        let path=parts.get(start..end).ok_or_else(invalid)?.iter().collect::<PathBuf>();
                        self.path_object(PATH,&path)?
                    }
                }
            }
            (PATH,"relativize")=>{
                let path=normalized(Path::new(self.text(this)?));
                let target=normalized(Path::new(self.text(first()?)?));
                if path.is_absolute()!=target.is_absolute(){return Err(Fault::new("java/lang/IllegalArgumentException","different roots"));}
                let common=path.components().zip(target.components()).take_while(|(a,b)|a==b).count();
                let mut out=PathBuf::new();
                for _ in path.components().skip(common){out.push("..");}
                out.extend(target.components().skip(common));
                self.path_object(PATH,&out)?
            }
            (PATH, "resolve" | "resolveSibling") => {
                let mut base = PathBuf::from(self.text(this)?);
                if m.name == "resolveSibling" { base.pop(); }
                base.push(self.text(first()?)?);
                self.path_object(PATH, &base)?
            }
            (PATH | FILE, "getParent" | "getParentFile" | "getName" | "getFileName" | "getPath"
                | "toFile" | "toPath" | "getAbsoluteFile" | "getAbsolutePath" | "toAbsolutePath"
                | "getCanonicalFile" | "getCanonicalPath" | "toRealPath" | "normalize") => {
                let path = Path::new(self.text(this)?);
                let output = match m.name {
                    "getParent" | "getParentFile" => {
                        let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
                            return Ok(Some(Null));
                        };
                        let root = &self.vm.plugins[self.principal].data_dir;
                        if self.addon_config(path, root) { root.clone() } else { parent.to_owned() }
                    }
                    "getName" | "getFileName" => PathBuf::from(path.file_name().unwrap_or_default()),
                    "getAbsoluteFile" | "getAbsolutePath" | "toAbsolutePath" => absolute(path)?,
                    "getCanonicalFile" | "getCanonicalPath" => self.metadata_path(this)?.0,
                    "toRealPath" => {
                        let (resolved,_)=self.metadata_path(this)?;
                        fs::metadata(&resolved).map_err(|error| if error.kind()==ErrorKind::NotFound {
                            Fault::new("java/nio/file/NoSuchFileException",path_string(&resolved))
                        } else { error.into() })?;
                        resolved
                    }
                    "normalize"=>normalized(path),
                    _ => path.to_owned(),
                };
                let ty = crate::vm::reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?;
                self.path_object(ty, &output)?
            }
            (PATH | FILE, "toURI" | "toUri") => {
                let path = absolute(self.text(this)?)?;
                let uri = self.allocate("java/net/URI",Data::Text(super::uri::file_url(&path)?))?;
                self.put(uri,"file",this)?;
                uri
            }
            (FILE, "deleteOnExit") => {
                let path = self.file_path(this)?;
                let files = &mut self.vm.plugins[self.principal].delete_on_exit;
                if files.len() >= 4096 { return Err(Fault::invalid("too many temporary files")); }
                if !files.contains(&path) { files.push(path); }
                Null
            }
            (FILES | FILE, "createTempFile" | "createTempDirectory") => {
                let offset = usize::from(m.descriptor.starts_with("(Ljava/nio/file/Path;"));
                let parent = if offset == 1 { first()? } else if m.class == FILE {
                    args.get(2).copied().unwrap_or_default()
                } else { Null };
                let dir = if parent == Null {
                    let root = &self.vm.plugins[self.principal].data_dir;
                    let dir = checked_path(root, &root.join(".tmp"))?;
                    create_directory(&dir,true)?;
                    dir
                } else { self.file_path(parent)? };
                let prefix = arg(args,offset)?;
                let prefix = if prefix == Null { "" } else { self.text(prefix)? };
                let suffix = if m.name == "createTempDirectory" { "" } else {
                    let suffix = arg(args,offset+1)?;
                    if suffix == Null { ".tmp" } else { self.text(suffix)? }
                };
                if prefix.contains(['/', '\\']) || suffix.contains(['/', '\\']) { return Err(denied()); }
                let random = getrandom::u64().map_err(|e| Fault::new("java/io/IOException",e.to_string()))?;
                let path = dir.join(format!("{prefix}{random}{suffix}"));
                let path = self.private_path(self.principal, &path)?;
                self.charge(1024)?;
                if m.name == "createTempDirectory" { create_directory(&path,false)?; }
                else { create_file(&path)?; }
                self.path_object(if m.class == FILE { FILE } else { PATH }, &path)?
            }
            (FILE,"renameTo")=>{
                let (Ok(from),Ok(to))=(self.file_path(this),self.file_path(first()?)) else{return Ok(Some(false.into()))};
                fs::rename(from,to).is_ok().into()
            }
            (FILES|"com/google/common/io/Files", "copy" | "move") => {
                let guava=m.class!=FILES;
                let from = first()?;
                let to = arg(args,1)?;
                let options = if let Some(&v) = args.get(2) { self.vm.heap.values(v)? } else { Default::default() };
                let replace = guava||options.iter().any(|&v| self.text(v).ok() == Some("REPLACE_EXISTING"));
                if !guava&&self.vm.heap.class(to)? != PATH {
                    let data = self.read_path(from)?;
                    self.stream_write(to,&data)?;
                    return Ok(Some(Long(data.len() as i64)));
                }
                let path = self.file_path(to)?;
                if !guava && self.vm.heap.class(from)? == PATH
                    && self.file_path(from).ok().and_then(|source|fs::canonicalize(source).ok()).is_some_and(|source|fs::canonicalize(&path).is_ok_and(|target|target==source)) {
                    return Ok(Some(to));
                }
                if path.exists() && !replace { return Err(Fault::new("java/nio/file/FileAlreadyExistsException",path_string(&path))); }
                if m.name == "move" {
                    let source=self.file_path(from)?;
                    let nested=absolute(self.text(to)?)?.starts_with(absolute(self.text(from)?)?);
                    match path.strip_prefix(&source).ok().and_then(|inner|inner.components().next()) {
                        Some(Component::Normal(aliased)) if !nested => move_children(&source,&path,aliased).map_err(|e|path_fault(e,&source))?,
                        _ => fs::rename(&source,&path).map_err(|e|path_fault(e,&source))?,
                    }
                    if guava{Null}else{to}
                }
                else {
                    if !guava && path.is_dir() && !path.is_symlink() {
                        fs::remove_dir(&path).map_err(|e|match e.kind(){
                            ErrorKind::DirectoryNotEmpty=>Fault::new("java/nio/file/DirectoryNotEmptyException",path_string(&path)),
                            _=>path_fault(e,&path),
                        })?;
                    }
                    let source_path = guava||self.vm.heap.class(from)? == PATH;
                    let bytes = if source_path { self.read_path(from)? } else { self.remaining_bytes(from)? };
                    self.write_file(&path,&bytes)?;
                    if guava{Null}else if source_path { to } else { Long(bytes.len() as i64) }
                }
            }
            (FILES | FILE, "delete" | "deleteIfExists") => {
                let path = match self.file_path(target()?) {
                    Err(_) if m.class == FILE => return Ok(Some(false.into())),
                    path => path?,
                };
                let result = if path.is_dir() { fs::remove_dir(path) } else { fs::remove_file(path) };
                match result {
                    Ok(_) if m.result() == "V" => Null,
                    Ok(_) => true.into(),
                    Err(e) if m.class == FILE || m.name == "deleteIfExists" && e.kind() == ErrorKind::NotFound => false.into(),
                    Err(e) => return Err(e.into()),
                }
            }
            (FILES, "isSymbolicLink") => self.resolve_file_path(target()?,true).is_ok_and(|p|p.is_symlink()).into(),
            (FILE | PATH, "compareTo") => Value::Int(super::strings::compare_strings(self.text(this)?,self.text(first()?)?)),
            (FILE | FILES, "isHidden") => {
                let path=Path::new(self.text(target()?)?);
                path.file_name().is_some_and(|name|name.as_encoded_bytes().starts_with(b".")).into()
            }
            (PATH | FILE, "isAbsolute") => Path::new(self.text(this)?).is_absolute().into(),
            (FILES | FILE, "exists" | "notExists" | "isDirectory" | "isFile" | "isRegularFile" | "canRead"
                | "canWrite" | "isReadable" | "isWritable" | "canExecute" | "isExecutable" | "length" | "lastModified") => {
                let value = target()?;
                let path = self.metadata_path(value);
                let readonly = path.as_ref().is_ok_and(|(_, readonly)| *readonly);
                let file = path.as_ref().ok().and_then(|(path, _)| fs::metadata(path).ok());
                match m.name {
                    "length" => Long(file.map_or(0, |f| f.len() as i64)),
                    "lastModified" => Long(file.and_then(|f| f.modified().ok()).map_or(0,attributes::millis)),
                    "isFile" | "isRegularFile" => file.is_some_and(|m| m.is_file()).into(),
                    "isDirectory" => file.is_some_and(|m| m.is_dir()).into(),
                    "notExists" => (path.is_ok() && file.is_none()).into(),
                    "canWrite" | "isWritable" => (!readonly && file.is_some_and(|m| !m.permissions().readonly())).into(),
                    "canExecute" | "isExecutable" => file.is_some_and(|m| attributes::executable(&m)).into(),
                    _ => file.is_some().into(),
                }
            }
            (FILE, "setWritable" | "setReadable" | "setExecutable") => {
                let enable = first()?.truth();
                let Ok(path) = self.file_path(this) else { return Ok(Some(false.into())) };
                self.charge(1024)?;
                attributes::set_permission(&path, m.name, enable).is_ok().into()
            }
            (FILES, "list" | "walk") | (FILE, "list" | "listFiles") => {
                let directory=target()?;
                let players=self.is_player_directory(directory);
                let requested=absolute(self.text(directory)?)?;
                let walk = m.name == "walk";
                let plugins=!walk && absolute(&self.vm.plugins[self.principal].data_dir)?.parent()==Some(&requested);
                let depth = if walk { args.get(1).and_then(|v| v.int().ok()).unwrap_or(i32::MAX) } else { 1 };
                let ty = if m.class == FILES { PATH } else if m.name == "listFiles" { FILE } else { "java/lang/String" };
                if m.class == FILE && !plugins && !players && !self.input_path(directory).is_ok_and(|(path,_)|path.is_dir()) {
                    return Ok(Some(Null));
                }
                let mut entries=if plugins{
                    let root=checked_path(&requested,&requested)?;
                    let mut paths=std::collections::BTreeSet::new();
                    for path in self.vm.classes.loaders.iter().map(|loader|&loader.jar.path)
                        .chain(self.vm.plugins.iter().map(|plugin|&plugin.data_dir)){
                        let path=absolute(path)?;
                        if path.parent()==Some(&root) && checked_path(&root,&path).is_ok() && path.exists(){
                            paths.insert(path);
                        }
                    }
                    let mut entries=Vec::with_capacity(paths.len());
                    for path in paths{
                        self.charge(128)?;
                        let path=if ty=="java/lang/String"{Path::new(path.file_name().ok_or_else(denied)?)}else{&path};
                        entries.push(self.path_object(ty,path)?);
                    }
                    entries
                }else if players{
                    let root=PathBuf::from(self.text(directory)?);
                    let mut entries=Vec::new();
                    if walk{entries.push(self.path_object(ty,&root)?);}
                    if depth>0{
                        for id in self.server()?.saved_players(){
                            self.charge(128)?;
                            let file=format!("{}.dat",calcite_java_core::uuid::uuid_to_string(id));
                            let path=if ty=="java/lang/String"{PathBuf::from(file)}else{root.join(file)};
                            entries.push(self.path_object(ty,&path)?);
                        }
                    }
                    entries
                }else{self.directory_entries(directory,depth,walk,ty)?};
                if m.class==FILE && let Some(&filter)=args.first() && filter!=Null{
                    let mut kept=Vec::new();
                    for entry in entries{
                        let accepted=if m.descriptor.starts_with("(Ljava/io/FilenameFilter;"){
                            let name=if ty==FILE{
                                let name=Path::new(self.text(entry)?).file_name().unwrap_or_default().to_string_lossy().into_owned();
                                self.string(name)?
                            }else{entry};
                            self.virtual_call(filter,"accept","(Ljava/io/File;Ljava/lang/String;)Z",&[this,name])?
                        }else{ self.virtual_call(filter,"accept","(Ljava/io/File;)Z",&[entry])? };
                        if accepted.truth(){kept.push(entry);}
                    }
                    entries=kept;
                }
                if m.class == FILES {
                    let stream=self.value_stream(super::streams::STREAM,entries)?;
                    self.put(stream,"directory",true.into())?;
                    stream
                }
                else { self.allocate(&crate::vm::array_type(ty), Data::Values(entries))? }
            }
            (FILES | FILE, "createDirectories" | "createDirectory" | "mkdir" | "mkdirs") => {
                if m.name=="createDirectories"&&self.field(first()?,archive::PROVIDER)==Null
                    &&let Ok((path,true))=self.metadata_path(first()?){
                    if !path.exists()&&self.region_path(&path).is_some_and(|region|!region_name(&region)){
                        self.charge(1024)?;
                        create_directory(&path,true)?;
                    }
                    if path.is_dir(){return Ok(Some(first()?));}
                }
                let path = match self.file_path(target()?) {
                    Err(_) if m.class == FILE => return Ok(Some(false.into())),
                    path => path?,
                };
                self.charge(1024)?;
                let existed = path.exists();
                let result = match m.name {
                    "mkdir" | "createDirectory" => {
                        let logical=absolute(self.text(target()?)?)?;
                        let mapped=path.parent().filter(|parent|!parent.exists()&&logical.parent().is_some_and(Path::is_dir));
                        mapped.map_or(Ok(()),|parent|create_directory(parent,true)).and_then(|()|create_directory(&path,false))
                    }
                    _ => create_directory(path,true),
                };
                if m.class == FILES {
                    result?;
                    first()?
                } else { (!existed && result.is_ok()).into() }
            }
            (FILES | FILE, "createFile" | "createNewFile") => {
                let path = self.file_path(target()?)?;
                self.charge(1024)?;
                let root=absolute(&self.vm.plugins[self.principal].data_dir)?;
                if path.parent()==Some(&root){create_directory(root,true)?;}
                match create_file(path) {
                    Ok(_) if m.class == FILES => first()?,
                    Ok(_) => true.into(),
                    Err(e) if m.class == FILE && e.kind() == ErrorKind::AlreadyExists => false.into(),
                    Err(e) => return Err(e.into()),
                }
            }
            (FILES, "readString" | "readAllBytes" | "readAllLines" | "lines" | "newInputStream" | "newBufferedReader") => {
                let bytes=self.read_path(first()?)?;
                match m.name {
                    "readString" => self.string(String::from_utf8_lossy(&bytes).into_owned())?,
                    "readAllLines" | "lines" => {
                        let lines = String::from_utf8_lossy(&bytes).lines()
                            .map(|s| self.string(s)).collect::<Result<_>>()?;
                        if m.name=="lines"{self.value_stream(super::streams::STREAM,lines)?}else{self.list(lines)?}
                    }
                    "newInputStream" => self.stream("java/io/ByteArrayInputStream", bytes)?,
                    "newBufferedReader" => self.stream("java/io/BufferedReader", bytes)?,
                    _ => self.allocate("[B", Data::Bytes(bytes))?,
                }
            }
            (FILES, "write" | "writeString") => {
                let path = self.file_path(first()?)?;
                let flags = args.last().and_then(|v| self.vm.heap.values(*v).ok()).unwrap_or_default();
                let option = |name| flags.iter().any(|&v| self.text(v).ok() == Some(name));
                if option("CREATE_NEW") && path.exists() {
                    return Err(Fault::new("java/nio/file/FileAlreadyExistsException",path_string(&path)));
                }
                let mut bytes = if option("APPEND") && path.is_file() { self.read_file(&path)? } else { Vec::new() };
                let value=arg(args,1)?;
                if m.descriptor.contains("Ljava/lang/Iterable;")||m.name=="writeString"{
                    let charset=if m.descriptor.contains("Ljava/nio/charset/Charset;"){self.text(arg(args,2)?)?.to_owned()}else{"UTF-8".into()};
                    let lines=if m.name=="writeString"{vec![value]}else{self.iterable_items(value)?};
                    let mut text=String::new();
                    for line in lines{
                        text.push_str(&self.describe(line,"")?);
                        if m.name=="write"{text.push('\n');}
                        if text.len()>MAX_FILE{return Err(Fault::new("java/io/IOException","output exceeds 32 MiB"));}
                    }
                    bytes.extend(super::charset::encode(&text,&charset)?);
                }else{bytes.extend_from_slice(self.bytes(value)?);}
                self.write_file(&path, &bytes)?;
                first()?
            }
            (zlib::DEFLATER|zlib::INFLATER,_)=>return self.zip_method(m,this,args),
            (compression::GZIP|compression::DEFLATE,"<init>")=>{
                self.start_compression(m,this,args)?;
                Null
            }
            ("java/util/zip/GZIPInputStream"|"java/util/zip/InflaterInputStream","<init>")=>{
                use std::io::Read;
                let inflater=if m.class=="java/util/zip/InflaterInputStream"&&args.len()>1{args[1]}else{Null};
                if let Some(size)=args.get(if inflater==Null{1}else{2})&&size.int()?<=0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid buffer size"));}
                let data=self.remaining_bytes(first()?)?;
                let mut bytes=Vec::new();
                let input:Box<dyn Read+'_>=if m.class=="java/util/zip/GZIPInputStream"{
                    Box::new(flate2::read::MultiGzDecoder::new(data.as_slice()))
                }else if self.field(inflater,"raw").truth(){Box::new(flate2::read::DeflateDecoder::new(data.as_slice()))}
                else{Box::new(flate2::read::ZlibDecoder::new(data.as_slice()))};
                input.take(MAX_FILE as u64+1).read_to_end(&mut bytes).map_err(|e|Fault::new("java/util/zip/ZipException",e.to_string()))?;
                if bytes.len()>MAX_FILE{return Err(Fault::new("java/io/IOException","expanded data exceeds 32 MiB"));}
                if inflater!=Null{
                    self.put(this,"inf",inflater)?;
                    self.put(inflater,"finished",true.into())?;
                    self.put(inflater,"getBytesRead",Long(data.len() as i64))?;
                    self.put(inflater,"getBytesWritten",Long(bytes.len() as i64))?;
                }
                self.charge(bytes.len()/8+1)?;
                self.vm.heap.reserve(bytes.len())?;
                self.object_mut(this)?.data=Data::Bytes(bytes);
                Null
            }
            ("java/io/FileInputStream" | "java/io/FileReader" | "java/io/InputStreamReader"
                | "java/io/PushbackInputStream" | "java/io/DataInputStream" | "java/io/BufferedReader" | "java/io/BufferedInputStream" | "java/io/ByteArrayInputStream"
                | "java/io/StringReader"|"java/io/CharArrayReader"|LINE_READER, "<init>") => {
                if m.class=="java/io/BufferedInputStream"&&self.field(first()?,"tcpSocket")!=Null{
                    let socket=self.field(first()?,"tcpSocket");
                    let size=args.get(1).map_or(Ok(8192),|v|v.int())?;
                    if size<=0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid buffer size"));}
                    self.put(this,"tcpSocket",socket)?;
                    self.put(this,"in",first()?)?;
                    self.put(socket,"readAhead",Int(size.min(65536)))?;
                    return Ok(Some(Null));
                }
                if m.class=="java/io/DataInputStream"&&self.field(first()?,"bufferSource")!=Null{
                    for key in ["bufferSource","bufferEnd"]{self.put(this,key,self.field(first()?,key))?;}
                    return Ok(Some(Null));
                }
                if m.class=="java/io/FileInputStream"{self.put(this,"file",first()?)?;}
                let input = match m.class {
                    "java/io/FileInputStream" | "java/io/FileReader" => self.read_path(first()?).map_err(|error| {
                        if error.class=="java/nio/file/NoSuchFileException" {Fault::new("java/io/FileNotFoundException",error.message)} else {error}
                    })?,
                    "java/io/ByteArrayInputStream" if args.len()==3=>{
                        let bytes=self.bytes(first()?)?;
                        let start=arg(args,1)?.int()? as usize;
                        let limit=arg(args,2)?.int()? as usize;
                        bytes.get(start..start.saturating_add(limit).min(bytes.len())).ok_or_else(index_error)?.to_vec()
                    }
                    "java/io/CharArrayReader"=>self.char_array_text(args)?.into_bytes(),
                    "java/io/ByteArrayInputStream" | "java/io/StringReader" => self.bytes(first()?)?.to_vec(),
                    "java/io/InputStreamReader" => {
                        let input = self.remaining_bytes(first()?)?;
                        let charset = args.get(1).map(|&v| self.text(v)).transpose()?.unwrap_or("UTF-8");
                        super::charset::decode(&input,charset)?.into_bytes()
                    }
                    _ => self.remaining_bytes(first()?)?,
                };
                self.vm.heap.reserve(input.len())?;
                self.object_mut(this)?.data = Data::Bytes(input);
                Null
            }
            ("java/security/DigestInputStream"|"java/security/DigestOutputStream","<init>")=>{
                let input=m.class.ends_with("InputStream");
                if !input{self.object_mut(this)?.data=Data::Bytes(Vec::new());}
                self.put(this,if input{"in"}else{"destination"},first()?)?;
                self.put(this,"digest",arg(args,1)?)?;
                self.put(this,"digestEnabled",true.into())?;
                Null
            }
            ("java/security/DigestInputStream"|"java/security/DigestOutputStream","on")=>{self.put(this,"digestEnabled",first()?)?;Null}
            ("java/security/DigestInputStream"|"java/security/DigestOutputStream","setMessageDigest")=>{self.put(this,"digest",first()?)?;Null}
            ("java/security/DigestInputStream"|"java/security/DigestOutputStream","getMessageDigest")=>self.field(this,"digest"),
            ("java/io/FilterReader"|"java/io/FilterInputStream","<init>")=>{
                let input=first()?;
                self.object(input)?;
                self.put(this,"in",input)?;
                if m.class=="java/io/FilterReader"{self.put(this,"lock",input)?;}
                Null
            }
            ("java/io/FilterReader"|"java/io/FilterInputStream","read"|"ready"|"available"|"mark"|"markSupported"|"reset"|"skip"|"close")=>{
                self.virtual_call(self.field(this,"in"),m.name,m.descriptor,args)?
            }
            ("java/io/FilterWriter","<init>")=>{
                let output=first()?;
                self.object(output)?;
                self.put(this,"out",output)?;
                self.put(this,"lock",output)?;
                self.put(this,"destination",output)?;
                self.object_mut(this)?.data=Data::Bytes(Vec::new());
                Null
            }
            ("java/io/FilterWriter","flush"|"close"|"write")=>{
                self.virtual_call(self.field(this,"out"),m.name,m.descriptor,args)?
            }
            (FILTER_OUTPUT,"<init>")=>{
                let output=first()?;
                self.object(output)?;
                self.put(this,"out",output)?;
                Null
            }
            (FILTER_OUTPUT,"write") if matches!(first()?,Int(_))=>{
                self.virtual_call(self.field(this,"out"),m.name,m.descriptor,args)?
            }
            (FILTER_OUTPUT,"write") if args.len()==1=>{
                let length=Int(self.bytes(first()?)?.len() as i32);
                self.virtual_call(this,"write","([BII)V",&[first()?,Int(0),length])?
            }
            (FILTER_OUTPUT,"write")=>{
                let (start,length)=(arg(args,1)?.int()?,arg(args,2)?.int()?);
                let size=self.bytes(first()?)?.len();
                let end=usize::try_from(start).ok().zip(usize::try_from(length).ok())
                    .and_then(|(start,length)|start.checked_add(length)).filter(|&end|end<=size).ok_or_else(index_error)?;
                for index in start as usize..end{
                    let byte=self.bytes(first()?)?[index] as i8;
                    self.virtual_call(this,"write","(I)V",&[Int(byte.into())])?;
                }
                Null
            }
            (FILTER_OUTPUT,"flush")=>self.virtual_call(self.field(this,"out"),m.name,m.descriptor,args)?,
            (FILTER_OUTPUT,"close")=>{
                if !self.field(this,"filterClosed").truth(){
                    self.put(this,"filterClosed",true.into())?;
                    let flushed=self.virtual_call(this,"flush","()V",&[]);
                    self.virtual_call(self.field(this,"out"),"close","()V",&[])?;
                    flushed?;
                }
                Null
            }
            ("java/io/StringWriter","getBuffer")=>self.field(this,"stringBuffer"),
            ("java/io/StringWriter","<init>")=>{
                if args.first().is_some_and(|size|matches!(size,Int(n) if *n<0)){
                    return Err(Fault::new("java/lang/IllegalArgumentException","negative buffer size"));
                }
                let buffer=self.allocate("java/lang/StringBuffer",Data::Text(String::new()))?;
                self.put(this,"stringBuffer",buffer)?;
                Null
            }
            ("java/io/FileOutputStream" | "java/io/FileWriter" | "java/io/PrintWriter" | "java/io/PrintStream" | "java/io/CharArrayWriter"
                | "java/io/DataOutputStream" | "java/io/BufferedOutputStream" | "java/io/OutputStreamWriter" | "java/io/BufferedWriter", "<init>")
                | (FILES, "newOutputStream" | "newBufferedWriter") => {
                let stream = if m.class == FILES {
                    self.new_object(if m.name == "newOutputStream" { "java/io/FileOutputStream" } else { "java/io/BufferedWriter" })?
                } else { this };
                let mut data = Vec::new();
                if m.class!="java/io/CharArrayWriter" {
                    let descriptor=m.descriptor.starts_with("(Ljava/io/FileDescriptor;");
                    let dest = if descriptor { self.descriptor_stream(first()?)? } else { first()? };
                    if descriptor || matches!(self.object(dest)?.data, Data::Bytes(_)|Data::File(_))
                        ||m.descriptor.starts_with("(Ljava/io/OutputStream;")||m.descriptor.starts_with("(Ljava/io/Writer;") {
                        self.put(stream,"destination",dest)?;
                        if matches!(m.class, "java/io/PrintWriter" | "java/io/PrintStream") && m.descriptor.contains(";Z"){
                            self.put(stream,"autoFlush",arg(args,1)?)?;
                        }
                    } else if m.class=="java/io/FileOutputStream"||m.name=="newOutputStream"{
                        let append=args.get(1).is_some_and(|v|matches!(v,Int(1)));
                        let options=if m.class==FILES{args.get(1).copied()}else{None};
                        self.output_channel(stream,dest,options,append)?;
                    } else {
                        let path = self.file_path(dest)?;
                        let append = args.get(1).is_some_and(|v| matches!(v, Int(1)));
                        self.put(stream,"append",append.into())?;
                        if append && path.is_file() { data = self.read_file(&path)?; }
                        else { self.write_file(&path, &[])?; }
                        self.put(stream, "file", dest)?;
                    }
                }
                self.vm.heap.reserve(data.len())?;
                self.object_mut(stream)?.data = Data::Bytes(data);
                if m.class == FILES { stream } else { Null }
            }
            ("java/io/InputStream"|"java/io/OutputStream","close") if matches!(self.object(this)?.data,Data::Empty)=>Null,
            (_, "close") if matches!(self.vm.heap.class(this).ok(),Some("java/io/ByteArrayInputStream"|"java/io/StringWriter"|"java/io/CharArrayWriter"))
                || self.is_instance(this,"java/io/ByteArrayOutputStream")? => Null,
            (_, "flush") => {
                let target=self.field(this,"destination");
                if target==Null||matches!(self.object(target)?.data,Data::File(_)){self.stream_flush(this)?;}else{self.virtual_call(target,"flush","()V",&[])?;}
                Null
            }
            (_, "close") if matches!(self.object(this)?.data,Data::Bytes(_))=>{
                if !self.field(this,"closed").truth(){
                    self.put(this,"closed",true.into())?;
                    let target=self.field(this,"destination");
                    if target==Null{self.stream_flush(this)?;}else{self.virtual_call(target,"close","()V",&[])?;}
                    self.object_mut(this)?.data=Data::Bytes(Vec::new());
                }
                Null
            }
            ("java/io/PushbackInputStream", "unread") => {
                let value = first()?;
                let bytes = if let Int(b) = value { vec![b as u8] } else {
                    let source = self.bytes(value)?;
                    let offset = args.get(1).map_or(Ok(0), |v| v.int())? as usize;
                    let n = args.get(2).map_or(Ok(source.len() as i32), |v| v.int())? as usize;
                    source.get(offset..offset.saturating_add(n)).ok_or_else(index_error)?.to_vec()
                };
                let cursor = self.field(this, "cursor").int().unwrap_or_default() as usize;
                let start = cursor.checked_sub(bytes.len()).ok_or_else(|| Fault::new("java/io/IOException","pushback buffer full"))?;
                let Data::Bytes(buffer) = &mut self.object_mut(this)?.data else { return Err(index_error()); };
                buffer.get_mut(start..cursor).ok_or_else(index_error)?.copy_from_slice(&bytes);
                self.put(this,"cursor",Int(start as i32))?;
                Null
            }
            (class,"mark"|"markSupported"|"reset") if class.ends_with("InputStream")||class.ends_with("Reader")=>{
                let supported=matches!(self.vm.heap.class(this)?,"java/io/BufferedReader"|LINE_READER|"java/io/StringReader"|"java/io/BufferedInputStream"|"java/io/ByteArrayInputStream");
                let cursor=self.field(this,"cursor").int().unwrap_or_default();
                match m.name{
                    "markSupported"=>supported.into(),
                    "mark"=>{
                        let limit=first()?.int()?;
                        if limit<0&&class.ends_with("Reader"){return Err(Fault::new("java/lang/IllegalArgumentException","negative readAheadLimit"));}
                        if supported{
                            self.put(this,"mark",Int(cursor))?;
                            self.put(this,"markLimit",Int(cursor.saturating_add(limit)))?;
                            self.put(this,"markLine",self.field(this,"lineNumber"))?;
                        }else if class.ends_with("Reader"){return Err(Fault::new("java/io/IOException","mark not supported"));}
                        Null
                    }
                    _=>{
                        let mark=self.field(this,"mark").int().ok();
                        let bounded=matches!(self.vm.heap.class(this)?,"java/io/BufferedReader"|LINE_READER|"java/io/BufferedInputStream");
                        if !supported||bounded&&(mark.is_none()||self.field(this,"markLimit").int()?<cursor){
                            return Err(Fault::new("java/io/IOException","invalid stream mark"));
                        }
                        self.put(this,"cursor",Int(mark.unwrap_or_default()))?;
                        self.put(this,"lineNumber",self.field(this,"markLine"))?;
                        Null
                    }
                }
            }
            ("java/io/BufferedReader","lines")=>{
                let method=Member::new("java/io/BufferedReader","readLine","()Ljava/lang/String;");
                let mut lines=Vec::new();
                loop{
                    self.charge(4)?;
                    let line=self.read_stream(method,this,&[])?;
                    if line==Null{break;}
                    lines.push(line);
                }
                self.value_stream(super::streams::STREAM,lines)?
            }
            (_,"transferTo") if this!=Null=>{
                let output=first()?;
                let data=self.remaining_bytes(this)?;
                let n=if m.descriptor.starts_with("(Ljava/io/Writer;"){String::from_utf8_lossy(&data).encode_utf16().count()}else{data.len()};
                self.stream_write(output,&data)?;
                Value::Long(n as i64)
            }
            (_,"readNBytes") if this!=Null=>{
                let (buffer,offset,length)=if args.len()==1{
                    let n=first()?.int()?;
                    if n<0{return Err(Fault::new("java/lang/IllegalArgumentException","length < 0"));}
                    (self.array("[B",&[Int(n.min(8192))])?,0,n)
                }else{(first()?,arg(args,1)?.int()?,arg(args,2)?.int()?)};
                let mut collected=Vec::new();
                let mut total=0;
                while total<length{
                    let (target,start,size)=if args.len()==1{(buffer,0,(length-total).min(8192))}else{(buffer,offset+total,length-total)};
                    let n=self.virtual_call(this,"read","([BII)I",&[target,Int(start),Int(size)])?.int()?;
                    if n<0{break;}
                    if args.len()==1{collected.extend_from_slice(&self.bytes(buffer)?[..n as usize]);}
                    total+=n;
                }
                if args.len()==1{self.allocate("[B",Data::Bytes(collected))?}else{Int(total)}
            }
            (LINE_READER,"getLineNumber")=>Int(self.field(this,"lineNumber").int().unwrap_or_default()),
            (LINE_READER,"setLineNumber")=>{self.put(this,"lineNumber",first()?)?;Null}
            (_, "readLine") if this != Null && self.vm.heap.class(this)? == LINE_READER => {
                let line=self.read_stream(m, this, args)?;
                if line!=Null{
                    let number=self.field(this,"lineNumber").int().unwrap_or_default();
                    self.put(this,"lineNumber",Int(number.wrapping_add(1)))?;
                }
                line
            }
            (_, "ready" | "available" | "read" | "readLine" | "readAllBytes" | "skip" | "skipBytes") if this != Null => {
                return self.read_stream(m, this, args).map(Some);
            }
            ("java/io/CharArrayWriter"|"java/io/ByteArrayOutputStream","size"|"reset"|"writeTo"|"toCharArray")=>{
                let chars=m.class=="java/io/CharArrayWriter";
                match m.name{
                    "reset"=>{self.object_mut(this)?.data=Data::Bytes(Vec::new());Null}
                    "size"=>Int(if chars{String::from_utf8_lossy(self.bytes(this)?).encode_utf16().count()}else{self.bytes(this)?.len()} as i32),
                    "writeTo"=>{
                        let data=self.bytes(this)?.to_vec();
                        self.stream_write(first()?,&data)?;
                        Null
                    }
                    _=>{
                        let units=String::from_utf8_lossy(self.bytes(this)?).encode_utf16().map(|ch|Int(i32::from(ch))).collect();
                        self.allocate("[C",Data::Values(units))?
                    }
                }
            }
            ("java/io/ByteArrayOutputStream", "<init>") => {
                self.object_mut(this)?.data = Data::Bytes(Vec::new());
                Null
            }
            ("java/io/ByteArrayOutputStream","toString") if m.descriptor.starts_with("(Ljava/")=>{
                let charset=self.text(first()?)?;
                let text=super::charset::decode(self.bytes(this)?,charset)?;
                self.charge(text.len())?;
                self.string(text)?
            }
            ("java/io/ByteArrayOutputStream", "toByteArray") => self.allocate("[B", Data::Bytes(self.bytes(this)?.to_vec()))?,
            (class, "append" | "write" | "print" | "println" | "newLine") if class.ends_with("Writer") || (class == "java/io/PrintStream" && m.name != "write") => {
                let array=m.descriptor.starts_with("([C");
                let mut text = if array{self.char_array_text(args)?}
                else if args.is_empty() { String::new() } else if matches!(first()?, Int(_)) && m.name == "write" {
                    self.describe(first()?, "C")?
                } else { self.describe(first()?, m.arguments().next().unwrap_or_default())? };
                if !array && args.len() == 3 {
                    let start = args[1].int()? as usize;
                    let len = args[2].int()? as usize;
                    let end = if m.name == "append" { len } else { start.saturating_add(len) };
                    let units = text.encode_utf16().collect::<Vec<_>>();
                    text = String::from_utf16_lossy(units.get(start..end).ok_or_else(index_error)?);
                }
                if matches!(m.name, "println" | "newLine") { text.push('\n'); }
                self.stream_write(this,text.as_bytes())?;
                if m.result() == "V" { Null } else { this }
            }
            ("java/io/PrintWriter" | "java/io/PrintStream", "printf" | "format") => {
                let format = self.text(arg(args, args.len().saturating_sub(2))?)?.to_owned();
                let values = self.vm.heap.values(*args.last().ok_or_else(|| Fault::missing(&m))?)?.to_vec();
                let text = self.string_format(&format, &values)?;
                let text = self.text(text)?.to_owned();
                self.stream_write(this, text.as_bytes())?;
                this
            }
            (class, "write") if class.ends_with("OutputStream") || matches!(class, "java/io/PrintStream" | "java/io/DataOutput") => {
                let bytes = if let Int(v) = first()? { vec![v as u8] } else {
                    let data = self.bytes(first()?)?;
                    let start = args.get(1).map_or(Ok(0), |x| x.int())? as usize;
                    let length = args.get(2).map_or(Ok(data.len() as i32), |x| x.int())? as usize;
                    data.get(start..start.saturating_add(length)).ok_or_else(index_error)?.to_vec()
                };
                self.stream_write(this, &bytes)?;
                Null
            }
            ("java/io/DataInput" | "java/io/DataOutput" | "java/io/DataInputStream" | "java/io/DataOutputStream", _) =>
                return self.data_stream(m, this, args),
            _ => return Ok(None),
        };
        if m.class==PATH && self.vm.heap.class(result).ok()==Some(PATH){
            let system=self.field(this,archive::PROVIDER);
            if system!=Null{self.put(result,archive::PROVIDER,system)?;}
        }
        Ok(Some(result))
    }

    pub(super) fn read_stream(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Value> {
        use Value::{Int, Long, Null};
        let handle=self.field(this,"fileChannel");
        let this=if handle==Null{this}else{handle};
        if m.name=="read"{
            let custom=matches!(&self.object(this)?.data,Data::Empty);
            if custom&&matches!(m.descriptor,"([C)I"|"([B)I"){
                let buffer=arg(args,0)?;
                let n=self.object(buffer)?.data.array_len()? as i32;
                let desc=if m.descriptor=="([C)I"{"([CII)I"}else{"([BII)I"};
                if let Some(result)=self.override_call(this,"read",desc,&[buffer,Int(0),Int(n)])?{return Ok(result);}
            }
            if args.is_empty()&&m.class.ends_with("Reader"){
                let buffer=self.array("[C",&[Int(1)])?;
                let input=[buffer,Int(0),Int(1)];
                let n=if custom{self.virtual_call(this,"read","([CII)I",&input)?}
                    else{self.read_stream(Member::new(m.class,"read","([CII)I"),this,&input)?};
                if n.int()?<=0{return Ok(Int(-1));}
                return Ok(self.vm.heap.values(buffer)?[0]);
            }
            if custom&&m.class=="java/io/InputStream"&&m.descriptor.starts_with("([B"){
                let buffer=arg(args,0)?;
                let n=self.object(buffer)?.data.array_len()?;
                let offset=args.get(1).map_or(Ok(0),|v|v.int())? as usize;
                let length=args.get(2).map_or(Ok(n as i32),|v|v.int())? as usize;
                if offset.saturating_add(length)>n{return Err(index_error());}
                for i in 0..length{
                    match self.virtual_call(this,"read","()I",&[]).and_then(Value::int) {
                        Ok(-1)=>return Ok(Int(if i==0{-1}else{i as i32})),
                        Ok(byte)=>self.object_mut(buffer)?.data.array_set(offset+i,Int(byte))?,
                        Err(e) if i!=0&&self.vm.classes.is_a(self.owner,&e.class,"java/io/IOException")?=>return Ok(Int(i as i32)),
                        Err(e)=>return Err(e),
                    }
                }
                return Ok(Int(length as i32));
            }
        }
        if m.name=="read"&&m.descriptor.starts_with("(Ljava/nio/CharBuffer;"){
            let buffer=arg(args,0)?;
            let n=self.field(buffer,"limit").int()?-self.field(buffer,"position").int()?;
            let array=self.array("[C",&[Int(n.min(8192))])?;
            let count=self.virtual_call(this,"read","([C)I",&[array])?.int()?;
            if count>0{self.virtual_call(buffer,"put","([CII)Ljava/nio/CharBuffer;",&[array,Int(0),Int(count)])?;}
            return Ok(Int(count));
        }
        let cursor = self.field(this, "cursor").int().unwrap_or_default().max(0) as usize;
        let channel_bytes;
        let bytes=if matches!(self.object(this)?.data,Data::File(_)){
            let length=match m.name{
                "read" if args.is_empty()=>1,
                "read"=>args.get(2).map_or_else(||self.bytes(arg(args,0)?).map(|v|v.len()),|n|n.int().map(|v|v as usize))?,
                "ready"=>return Ok((cursor<self.channel_length(this)?).into()),
                "available"=>return Ok(Int(self.channel_length(this)?.saturating_sub(cursor) as i32)),
                _=>MAX_FILE,
            };
            channel_bytes=self.read_channel(this,Some(cursor),length)?;
            channel_bytes.as_slice()
        }else{self.unread_slice(this,cursor)?};
        let (consumed, result) = match m.name {
            "ready"=>return Ok((!bytes.is_empty()).into()),
            "available" => return Ok(Int(bytes.len() as i32)),
            "skipBytes"=>{
                let n=bytes.len().min(arg(args,0)?.int()?.max(0) as usize);
                (n,Int(n as i32))
            }
            "skip" => {
                let n = bytes.len().min(arg(args, 0)?.long()?.max(0) as usize);
                (n, Long(n as i64))
            }
            "readAllBytes" => {
                let n = bytes.len();
                (n, self.allocate("[B", Data::Bytes(bytes.to_vec()))?)
            }
            "readLine" => {
                if bytes.is_empty() { return Ok(Null); }
                let n = bytes.iter().position(|c| matches!(c, b'\n' | b'\r')).unwrap_or(bytes.len());
                let size = if bytes.get(n..n + 2) == Some(b"\r\n") { n + 2 } else { (n + 1).min(bytes.len()) };
                (size, self.string(String::from_utf8_lossy(&bytes[..n]).into_owned())?)
            }
            _ if m.descriptor.starts_with("([C") => {
                let buffer = arg(args,0)?;
                let offset = args.get(1).map_or(Ok(0), |v| v.int())? as usize;
                let capacity = self.vm.heap.values(buffer)?.len();
                let len = args.get(2).map_or(Ok(capacity as i32), |v| v.int())? as usize;
                if offset.saturating_add(len) > capacity { return Err(index_error()); }
                if len == 0 { return Ok(Int(0)); }
                let mut units = Vec::with_capacity(len.min(bytes.len()).saturating_add(1));
                let pending = self.field(this,"pending");
                if pending != Null { units.push(pending); }
                let mut consumed = 0;
                for ch in std::str::from_utf8(bytes).map_err(|_| Fault::new("java/io/IOException","invalid text"))?.chars() {
                    if units.len() >= len { break; }
                    consumed += ch.len_utf8();
                    units.extend(ch.encode_utf16(&mut [0;2]).iter().map(|&w| Int(i32::from(w))));
                }
                if units.is_empty() { return Ok(Int(-1)); }
                let next = if units.len() > len { units.pop().unwrap_or_default() } else { Null };
                self.put(this,"pending",next)?;
                self.vm.heap.values_mut(buffer)?[offset..offset+units.len()].copy_from_slice(&units);
                (consumed, Int(units.len() as i32))
            }
            _ if args.is_empty() => match bytes.first() {
                Some(&b) => (1, Int(i32::from(b))),
                None => (0, Int(-1)),
            }
            _ => {
                let buffer = args[0];
                let offset = args.get(1).map_or(Ok(0), |v| v.int())? as usize;
                let len = args.get(2).map_or(Ok(self.bytes(buffer)?.len() as i32), |v| v.int())? as usize;
                if offset.saturating_add(len) > self.bytes(buffer)?.len() { return Err(index_error()); }
                if len == 0 { return Ok(Int(0)); }
                if bytes.is_empty() { return Ok(Int(-1)); }
                let n = len.min(bytes.len());
                let source = bytes[..n].to_vec();
                let Data::Bytes(buf) = &mut self.object_mut(buffer)?.data else { return Err(Fault::missing(&m)); };
                buf[offset..offset + n].copy_from_slice(&source);
                (n, Int(n as i32))
            }
        };
        self.advance_stream(this,cursor,consumed)?;
        Ok(result)
    }
}

pub(super) fn index_error() -> Fault {
    Fault::new("java/lang/IndexOutOfBoundsException", "invalid buffer range")
}

#[cfg(test)]
#[test]
fn string_writer_shares_its_buffer() -> Result<()> {
    let mut plugins = crate::vm::test_plugins();
    let mut vm = Execution::new(&mut plugins, None, 0);
    let writer = vm.new_object("java/io/StringWriter")?;
    vm.virtual_call(writer, "<init>", "()V", &[])?;
    vm.stream_write(writer, b"first")?;
    let buffer = vm.virtual_call(writer, "getBuffer", "()Ljava/lang/StringBuffer;", &[])?;
    let suffix = vm.string(" second")?;
    vm.virtual_call(buffer, "append", "(Ljava/lang/String;)Ljava/lang/StringBuffer;", &[suffix])?;
    vm.stream_write(writer, b" third")?;
    assert_eq!(vm.describe(writer, "")?, "first second third");
    assert_eq!(vm.text(buffer)?, "first second third");
    Ok(())
}
