use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::{Data,Execution,Fault,Member,Result,Value,FILES,PATH,arg};

pub(super) const DIRECTORY:&str="java/nio/file/DirectoryStream";
pub(super) const SERVICE:&str="java/nio/file/WatchService";
pub(super) const KEY:&str="java/nio/file/WatchKey";
pub(super) const EVENT:&str="java/nio/file/WatchEvent";
pub(super) const KIND:&str="java/nio/file/WatchEvent$Kind";

type Snapshot=BTreeMap<String,(u64,u64)>;

fn closed()->Fault{
    Fault::new("java/nio/file/ClosedWatchServiceException","directory watch closed")
}

impl Execution<'_> {
    fn directory_stream(&mut self,args:&[Value])->Result<Value>{
        let path=arg(args,0)?;
        let mut items=if self.field(path,super::archive::PROVIDER)!=Value::Null{
            self.archive_directory(path,false,1)?
        }else{self.directory_entries(path,1,false,PATH)?};
        if let Some(&filter)=args.get(1){
            if self.vm.heap.class(filter)?=="java/lang/String" {
                let pattern=glob::Pattern::new(self.text(filter)?).map_err(|e|Fault::new("java/util/regex/PatternSyntaxException",e.to_string()))?;
                items.retain(|v|self.text(*v).ok().and_then(|s|Path::new(s).file_name()).is_some_and(|s|pattern.matches_path(Path::new(s))));
            }else{
                let mut selected=Vec::new();
                for entry in items {
                    if self.virtual_call(filter,"accept","(Ljava/lang/Object;)Z",&[entry])?.truth(){selected.push(entry);}
                }
                items=selected;
            }
        }
        self.allocate(DIRECTORY,Data::Values(items))
    }

    fn watch_snapshot(&mut self,directory:Value)->Result<Snapshot> {
        let mut entries=Snapshot::new();
        let path=self.file_path(directory)?;
        for item in fs::read_dir(path)? {
            self.charge(256)?;
            if entries.len()>=16_384 {return Err(Fault::invalid("watched directory too large"));}
            let item=item?;
            let Ok(name)=item.file_name().into_string() else{continue};
            let Ok(metadata)=fs::symlink_metadata(item.path()) else{continue};
            if metadata.is_symlink() {continue;}
            let modified=metadata.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map_or(0,|d|d.as_nanos() as u64);
            entries.insert(name,(modified,metadata.len()));
        }
        Ok(entries)
    }

    fn save_snapshot(&mut self,key:Value,snapshot:&Snapshot)->Result<()> {
        let bytes=serde_json::to_vec(snapshot).map_err(|e|Fault::invalid(e.to_string()))?;
        self.vm.heap.reserve(bytes.len())?;
        self.object_mut(key)?.data=Data::Bytes(bytes);
        Ok(())
    }

    fn watch_key(&mut self,directory:Value,service:Value,kinds:Value)->Result<Value>{
        if self.field(service,"closed").truth(){return Err(closed());}
        if self.vm.heap.values(kinds)?.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","missing watch kinds"));}
        for &key in self.vm.heap.values(service)?.iter(){
            if self.field(key,"valid").truth()&&self.equal(self.field(key,"directory"),directory){
                self.put(key,"kinds",kinds)?;
                return Ok(key);
            }
        }
        let snapshot=self.watch_snapshot(directory)?;
        let key=self.new_object(KEY)?;
        self.put(key,"directory",directory)?;
        self.put(key,"kinds",kinds)?;
        self.put(key,"valid",true.into())?;
        self.save_snapshot(key,&snapshot)?;
        self.vm.heap.reserve(size_of::<Value>())?;
        self.vm.heap.values_mut(service)?.push(key);
        Ok(key)
    }

    fn poll_watch(&mut self,service:Value)->Result<Value>{
        if self.field(service,"closed").truth(){return Err(closed());}
        for key in self.vm.heap.values(service)?.to_vec(){
            if !self.field(key,"valid").truth()||self.field(key,"signalled").truth(){continue;}
            self.charge(256)?;
            let directory=self.field(key,"directory");
            let previous:Snapshot=serde_json::from_slice(self.bytes(key)?).map_err(|e|Fault::invalid(e.to_string()))?;
            let next=match self.watch_snapshot(directory){
                Ok(snapshot)=>snapshot,
                Err(error) if matches!(error.class.as_str(),"java/nio/file/NoSuchFileException"|"java/nio/file/NotDirectoryException")=>{
                    self.put(key,"valid",false.into())?;
                    return Ok(key);
                }
                Err(error)=>return Err(error)
            };
            if previous==next {continue;}
            let changes=previous.iter().filter_map(|(name,old)|match next.get(name) {
                None=>Some(("ENTRY_DELETE",name)),
                Some(new) if new!=old=>Some(("ENTRY_MODIFY",name)),
                _=>None,
            }).chain(next.keys().filter(|name|!previous.contains_key(*name)).map(|name|("ENTRY_CREATE",name)));
            let kinds=self.vm.heap.values(self.field(key,"kinds"))?.to_vec();
            let mut events=Vec::new();
            for (kind,name) in changes {
                if !kinds.iter().any(|v|self.text(*v).ok()==Some(kind)){continue;}
                let overflow=events.len()>=512;
                let event=self.new_object(EVENT)?;
                let kind=self.named(KIND,if overflow{"OVERFLOW"}else{kind})?;
                let context=if overflow{Value::Null}else{self.path_object(PATH,Path::new(name))?};
                self.put(event,"kind",kind)?;
                self.put(event,"context",context)?;
                events.push(event);
                if overflow{break;}
            }
            self.save_snapshot(key,&next)?;
            if !events.is_empty(){
                let list=self.list(events)?;
                self.put(key,"events",list)?;
                self.put(key,"signalled",true.into())?;
                return Ok(key);
            }
        }
        Ok(Value::Null)
    }

    pub(super) fn watch_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match (m.class,m.name){
            (FILES,"newDirectoryStream")=>self.directory_stream(args)?,
            (DIRECTORY,"iterator")=>{
                if self.field(this,"closed").truth()||self.field(this,"iterated").truth(){return Err(Fault::new("java/lang/IllegalStateException","directory iterator already consumed"));}
                self.put(this,"iterated",true.into())?;
                let list=self.list(self.vm.heap.values(this)?.to_vec())?;
                self.virtual_call(list,"iterator","()Ljava/util/Iterator;",&[])?
            }
            (DIRECTORY|SERVICE,"close")=>{
                if m.class==SERVICE{
                    for key in self.vm.heap.values(this)?.to_vec(){self.put(key,"valid",false.into())?;}
                }
                self.vm.heap.values_mut(this)?.clear();
                self.put(this,"closed",true.into())?;
                if m.class==SERVICE{self.monitor_notify(this,true)?;}
                Null
            }
            (_,"newWatchService")=>self.allocate(SERVICE,Data::Values(Vec::new()))?,
            (PATH,"register")=>self.watch_key(this,arg(args,0)?,arg(args,1)?)?,
            (SERVICE,"poll"|"take")=>{
                let key=self.poll_watch(this)?;
                if m.name=="take"&&key==Null{
                    if let Some(worker)=self.active_worker(){self.put(worker,"monitor",this)?;}
                    return Err(self.pause_worker(4,true));
                }
                if let Some(worker)=self.active_worker() && !args.is_empty(){
                    let waiting=self.field(worker,"polling")==this;
                    self.put(worker,"polling",Null)?;
                    let ticks=crate::api::scheduler::time_ticks(self.text(arg(args,1)?)?,arg(args,0)?.long()?)?;
                    if !waiting&&ticks>0&&key==Null{
                        self.put(worker,"polling",this)?;
                        self.put(worker,"monitor",this)?;
                        return Err(self.pause_worker(ticks,true));
                    }
                }
                key
            }
            (KEY,"isValid")=>self.field(this,"valid"),
            (KEY,"cancel")=>{self.put(this,"valid",false.into())?;Null}
            (KEY,"watchable")=>self.field(this,"directory"),
            (KEY,"pollEvents")=>{
                let events=self.field(this,"events");
                self.put(this,"events",Null)?;
                if events==Null{self.list(Vec::new())?}else{events}
            }
            (KEY,"reset")=>{self.put(this,"signalled",false.into())?;self.field(this,"valid")}
            (EVENT,"kind"|"context")=>self.field(this,m.name),
            (EVENT,"count")=>Value::Int(1),
            (KIND,"name")=>self.string(self.text(this)?.to_owned())?,
            (KIND,"type")=>self.vm.heap.class_object(self.owner,if self.text(this)?=="OVERFLOW"{"java/lang/Object"}else{PATH})?,
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
