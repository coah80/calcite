use std::collections::BTreeMap;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value,Fault};
use crate::{Plugins,Server,Sender};

pub(super) const COMPARATOR:&str="org/bukkit/help/HelpTopicComparator";
pub(super) const NAME_COMPARATOR:&str="org/bukkit/help/HelpTopicComparator$TopicNameComparator";
pub(super) const MAP:&str="org/bukkit/help/HelpMap";
pub(super) const SIMPLE:&str="org/bukkit/craftbukkit/help/SimpleHelpMap";
pub(super) const GENERIC:&str="org/bukkit/help/GenericCommandHelpTopic";
pub(super) const INDEX:&str="org/bukkit/help/IndexHelpTopic";
pub(super) const TOPIC:&str="org/bukkit/help/HelpTopic";
pub(super) const CUSTOM:&str="org/bukkit/craftbukkit/help/CustomHelpTopic";
const SENDER:&str="(Lorg/bukkit/command/CommandSender;)Z";

#[derive(Default)]
pub(super) struct Help{
    factories:BTreeMap<String,(usize,Value)>,
    topics:BTreeMap<String,(usize,Value)>,
}

impl Help{
    pub fn remove(&mut self,id:usize){
        self.factories.retain(|_,(owner,_)|id!=*owner);
        self.topics.retain(|_,(owner,_)|id!=*owner);
    }
    pub fn roots(&self,values:&mut Vec<Value>){
        values.extend(self.topics.values().chain(self.factories.values()).map(|v|v.1));
    }
}

impl Plugins{
    pub(super) fn command_help(&mut self,server:&mut dyn Server,from:Sender,line:&str)->bool{
        let Some(name)=line.split_whitespace().nth(1)else{return false;};
        let key=name.to_ascii_lowercase();
        let command=self.bindings.commands.get(&key).or_else(||key.strip_prefix('/').and_then(|k|self.bindings.commands.get(k))).copied();
        let Some(owner)=command.map(|c|c.owner).or_else(||self.bindings.help.topics.get(&key).map(|v|v.0))else{return false;};
        self.attempt(Some(server),owner,"command help",|exec|{
            let sender=exec.sender(from)?;
            let topic=if let Some(command)=command{
                if !exec.can_execute(command.object,from)?{return Ok(false);}
                exec.help_for_command(command.object)?
            }else{exec.vm.bindings.help.topics.get(&key).map_or(Value::Null,|v|v.1)};
            if topic==Value::Null||!exec.virtual_call(topic,"canSee",SENDER,&[sender])?.truth(){return Ok(false);}
            let msg=exec.virtual_call(topic,"getFullText","(Lorg/bukkit/command/CommandSender;)Ljava/lang/String;",&[sender])?;
            let text=exec.text(msg)?.to_owned();
            exec.server_mut()?.send(from,&text);
            Ok(true)
        }).unwrap_or(false)
    }
}

impl Execution<'_>{
    fn help_for_command(&mut self,object:Value)->Result<Value>{
        let label=self.text(self.field(object,"commandLabel"))?.to_owned();
        let name=format!("/{label}");
        if let Some(&(_,topic))=self.vm.bindings.help.topics.get(&name){return Ok(topic);}
        for (class,(_,factory)) in self.vm.bindings.help.factories.clone(){
            if self.is_instance(object,&class)?{
                return self.virtual_call(factory,"createTopic","(Lorg/bukkit/command/Command;)Lorg/bukkit/help/HelpTopic;",&[object]);
            }
        }
        let topic=self.new_object(GENERIC)?;
        self.initialize_command_help(topic,object)?;
        Ok(topic)
    }

    fn initialize_command_help(&mut self,topic:Value,object:Value)->Result<()>{
        let label=self.text(self.field(object,"commandLabel"))?.to_owned();
        let name=format!("/{label}");
        self.put(topic,"object",object)?;
        let description=self.text(self.field(object,"description")).unwrap_or_default().to_owned();
        let usage=self.text(self.field(object,"usage")).unwrap_or(&name).replace("<command>",&label);
        for (key,text) in [("name",name),("fullText",format!("{description}\n{usage}").trim().to_owned()),("shortText",description)]{
            let s=self.string(text)?;
            self.put(topic,key,s)?;
        }
        Ok(())
    }

    pub(super) fn help_topic_map(&mut self)->Result<Value>{
        let map=self.named(SIMPLE,"server")?;
        let existing=self.field(map,"helpTopics");
        if existing!=Value::Null{return Ok(existing);}
        let topics=self.vm.bindings.help.topics.values().map(|v|v.1).collect::<Vec<_>>();
        let mut pairs=Vec::new();
        for topic in topics{
            let name=self.virtual_call(topic,"getName","()Ljava/lang/String;",&[])?;
            pairs.push((name,topic));
        }
        let value=self.allocate("java/util/TreeMap",Data::Map(pairs))?;
        self.put(map,"helpTopics",value)?;
        Ok(value)
    }

    fn mirrored_topics(&mut self)->Result<Value>{
        let map=self.named(SIMPLE,"server")?;
        Ok(self.field(map,"helpTopics"))
    }

    pub(super) fn help_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (COMPARATOR,"helpTopicComparatorInstance")=>self.named(COMPARATOR,"topics")?,
            (COMPARATOR,"topicNameComparatorInstance")=>self.named(NAME_COMPARATOR,"names")?,
            (COMPARATOR|NAME_COMPARATOR,"compare")=>{
                let names=if m.class==COMPARATOR{
                    [self.virtual_call(first()?,"getName","()Ljava/lang/String;",&[])?,
                     self.virtual_call(arg(args,1)?,"getName","()Ljava/lang/String;",&[])?]
                }else{[first()?,arg(args,1)?]};
                let (a,b)=(self.text(names[0])?,self.text(names[1])?);
                Value::Int(a.starts_with('/').cmp(&b.starts_with('/')).then_with(||calcite_java_core::character::compare_ignore_case(a,b)) as i32)
            }
            (_,"getHelpMap")=>self.named(SIMPLE,"server")?,
            (MAP|SIMPLE,"registerHelpTopicFactory")=>{
                let class=self.text(first()?)?.to_owned();
                self.vm.bindings.help.factories.insert(class,(self.owner,arg(args,1)?));
                Null
            }
            (MAP|SIMPLE,"addTopic")=>{
                let name=self.virtual_call(first()?,"getName","()Ljava/lang/String;",&[])?;
                let key=self.text(name)?.to_ascii_lowercase();
                if self.vm.bindings.help.topics.contains_key(&key){return Ok(Some(Null));}
                self.vm.bindings.help.topics.insert(key,(self.owner,first()?));
                let mirror=self.mirrored_topics()?;
                if mirror!=Null{
                    self.virtual_call(mirror,"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",&[name,first()?])?;
                }
                Null
            }
            (MAP|SIMPLE,"getHelpTopic")=>{
                let key=self.text(first()?)?.to_ascii_lowercase();
                let mirror=self.mirrored_topics()?;
                if let Some(&(_,topic))=self.vm.bindings.help.topics.get(&key){topic}
                else if mirror!=Null&&self.virtual_call(mirror,"containsKey","(Ljava/lang/Object;)Z",&[first()?])?.truth(){
                    self.virtual_call(mirror,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?
                }
                else if let Some(cmd)=key.strip_prefix('/').and_then(|k|self.vm.bindings.commands.get(k)){self.help_for_command(cmd.object)?}
                else{Null}
            }
            (MAP|SIMPLE,"getHelpTopics")=>{
                let mut topics=self.vm.bindings.help.topics.values().map(|v|v.1).collect::<Vec<_>>();
                let mirror=self.mirrored_topics()?;
                if mirror!=Null{
                    let values=self.virtual_call(mirror,"values","()Ljava/util/Collection;",&[])?;
                    for topic in self.iterable_items(values)?{
                        if !topics.contains(&topic){topics.push(topic);}
                    }
                }
                let mut commands=self.vm.bindings.commands.values().map(|c|c.object).collect::<Vec<_>>();
                commands.sort_by_key(|v|v.index().unwrap_or(0));
                commands.dedup();
                for object in commands{
                    self.charge(32)?;
                    let topic=self.help_for_command(object)?;
                    if topic!=Null&&!topics.contains(&topic){topics.push(topic);}
                }
                self.list(topics)?
            }
            (MAP|SIMPLE,"getIgnoredPlugins")=>self.list(Vec::new())?,
            (MAP|SIMPLE,"clear")=>{
                self.vm.bindings.help.topics.clear();
                let mirror=self.mirrored_topics()?;
                if mirror!=Null{self.virtual_call(mirror,"clear","()V",&[])?;}
                Null
            }
            (INDEX,"<init>")=>{
                for (&value,field) in args.iter().zip(["name","shortText","amendedPermission","allTopics","preamble"]){
                    self.put(this,field,value)?;
                }
                Null
            }
            (GENERIC,"<init>")=>{self.initialize_command_help(this,first()?)?;Null}
            (CUSTOM,"<init>")=>{
                for (&value,field) in args.iter().zip(["name","shortText","fullText"]){
                    self.put(this,field,value)?;
                }
                if !self.text(arg(args,3)?).unwrap_or_default().is_empty(){self.put(this,"amendedPermission",arg(args,3)?)?;}
                Null
            }
            (TOPIC,"<init>")=>Null,
            (TOPIC|GENERIC|INDEX|CUSTOM,"getName")=>self.field(this,"name"),
            (TOPIC|GENERIC|INDEX|CUSTOM,"getShortText")=>self.field(this,"shortText"),
            (TOPIC|GENERIC|INDEX,"getFullText") if self.field(this,"allTopics")!=Null=>{
                let mut lines=Vec::new();
                if let Ok(preamble)=self.text(self.field(this,"preamble")){lines.push(preamble.to_owned());}
                for topic in self.iterable_items(self.field(this,"allTopics"))?{
                    if !self.virtual_call(topic,"canSee",SENDER,&[first()?])?.truth(){continue;}
                    let name=self.virtual_call(topic,"getName","()Ljava/lang/String;",&[])?;
                    let text=self.virtual_call(topic,"getShortText","()Ljava/lang/String;",&[])?;
                    lines.push(format!("§6{}: §f{}",self.text(name)?,self.text(text)?));
                    if lines.len()>=1024{break;}
                }
                self.string(lines.join("\n"))?
            }
            (TOPIC|GENERIC|INDEX|CUSTOM,"getFullText")=>self.field(this,"fullText"),
            (TOPIC|GENERIC|INDEX|CUSTOM,"amendCanSee")=>{self.put(this,"amendedPermission",first()?)?;Null}
            (TOPIC|GENERIC|INDEX|CUSTOM,"canSee")=>{
                let from=self.as_sender(first()?).ok_or_else(Fault::null)?;
                let command=self.field(this,"object");
                if let Ok(perm)=self.text(self.field(this,"amendedPermission")){
                    self.allowed(from,&perm.to_owned())?.into()
                }else{(command==Null||self.can_execute(command,from)?).into()}
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
