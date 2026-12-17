use super::{B_EVENT,V_EVENT};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const B_PING:&str="net/md_5/bungee/api/ServerPing";
pub(super) const B_PLAYERS:&str="net/md_5/bungee/api/ServerPing$Players";
pub(super) const B_VERSION:&str="net/md_5/bungee/api/ServerPing$Protocol";
pub(super) const B_SAMPLE:&str="net/md_5/bungee/api/ServerPing$PlayerInfo";
pub(super) const B_ICON:&str="net/md_5/bungee/api/Favicon";
pub(super) const V_PING:&str="com/velocitypowered/api/proxy/server/ServerPing";
pub(super) const V_PLAYERS:&str="com/velocitypowered/api/proxy/server/ServerPing$Players";
pub(super) const V_VERSION:&str="com/velocitypowered/api/proxy/server/ServerPing$Version";
pub(super) const V_SAMPLE:&str="com/velocitypowered/api/proxy/server/ServerPing$SamplePlayer";
pub(super) const V_ICON:&str="com/velocitypowered/api/util/Favicon";
const BUILDER:&str="com/velocitypowered/api/proxy/server/ServerPing$Builder";

pub(super) fn native(class:&str)->bool{
    matches!(class,BUILDER|V_PING|V_PLAYERS|V_VERSION|V_SAMPLE|V_ICON|B_PING|B_PLAYERS|B_VERSION|B_SAMPLE|B_ICON)
}

impl Execution<'_>{
    fn copy_ping(&mut self,source:Value,class:&str)->Result<Value>{
        let target=self.copy_object(source,class)?;
        let players=self.field(source,"players");
        if players!=Value::Null{
            let copied=self.copy_object(players,V_PLAYERS)?;
            let sample=self.copy_object(self.field(players,"sample"),"java/util/ArrayList")?;
            self.put(copied,"sample",sample)?;
            self.put(target,"players",copied)?;
        }
        Ok(target)
    }

    fn ping_sample_id(&mut self,sample:Value,id:Value)->Result<()>{
        let uuid=if self.vm.heap.class(id).ok()==Some("java/lang/String"){
            let id=calcite_java_core::uuid::uuid_from_string(self.text(id)?).ok_or_else(||Fault::invalid("invalid sample uuid"))?;
            self.uuid(id)?
        }else{id};
        self.put(sample,"uuid",uuid)
    }

    pub(super) fn proxy_ping_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (V_EVENT|B_EVENT,"<init>")=>{
                self.put(this,"client",first()?)?;
                self.put(this,"ping",arg(args,1)?)?;
                if m.class==B_EVENT{self.put(this,"callback",arg(args,2)?)?;}
                Null
            }
            (B_PING,"<init>")=>{
                for (i,key) in ["version","players","description","favicon"].into_iter().enumerate(){
                    self.put(this,key,arg(args,i)?)?;
                }
                Null
            }
            (V_PING,"builder")=>{
                let builder=self.new_object(BUILDER)?;
                let players=self.new_object(V_PLAYERS)?;
                let sample=self.list(Vec::new())?;
                self.put(players,"sample",sample)?;
                self.put(players,"online",Value::Int(0))?;
                self.put(players,"max",Value::Int(0))?;
                self.put(builder,"players",players)?;
                builder
            }
            (V_EVENT|B_EVENT,"getConnection")=>self.field(this,"client"),
            (V_EVENT,"getPing")|(B_EVENT,"getResponse")=>self.field(this,"ping"),
            (V_EVENT,"setPing")|(B_EVENT,"setResponse")=>{
                self.put(this,"ping",first()?)?;
                Null
            }
            (B_EVENT,"registerIntent"|"completeIntent")=>{
                let count=self.field(this,"pending").int().unwrap_or_default();
                let next=if m.name=="registerIntent"{count+1}else{count-1};
                if next<0{return Err(Fault::new("java/lang/IllegalStateException","unexpected ping intent completion"));}
                self.put(this,"pending",Value::Int(next))?;
                self.complete_proxy_event(this)?;
                Null
            }
            (B_PING|V_PING|BUILDER,"getDescriptionComponent")=>self.field(this,"description"),
            (B_PING,"getDescription")=>{
                let message=self.message(self.field(this,"description"))?;
                self.string(message.serialize_legacy('§',true,true))?
            }
            (B_PING|V_PING|BUILDER,"getVersion")=>self.field(this,"version"),
            (B_PING,"getPlayers")=>if self.field(this,"hidden").truth(){Null}else{self.field(this,"players")},
            (V_PING,"getPlayers")=>{
                let players=if self.field(this,"hidden").truth(){Null}else{self.field(this,"players")};
                self.boxed("java/util/Optional",players)?
            }
            (V_PING|BUILDER,"getFavicon")=>self.boxed("java/util/Optional",self.field(this,"favicon"))?,
            (B_PING,"getFaviconObject")=>self.field(this,"favicon"),
            (B_PING,"getFavicon")=>{
                let favicon=self.field(this,"favicon");
                if favicon==Null{Null}else{self.string(self.text(favicon)?.to_owned())?}
            }
            (B_PING,"setPlayers"|"setVersion"|"setDescription"|"setDescriptionComponent"|"setFavicon")=>{
                let field=match m.name{
                    "setPlayers"=>"players","setVersion"=>"version","setFavicon"=>"favicon",_=>"description"
                };
                if field=="players"{self.put(this,"hidden",(first()?==Null).into())?;}
                self.put(this,field,first()?)?;
                Null
            }
            (B_VERSION|V_VERSION,"<init>")=>{
                let swapped=m.arguments().next()==Some("I");
                self.put(this,"name",arg(args,usize::from(swapped))?)?;
                self.put(this,"protocol",arg(args,usize::from(!swapped))?)?;
                Null
            }
            (B_VERSION|V_VERSION|B_SAMPLE|V_SAMPLE,"getName")=>self.field(this,"name"),
            (B_VERSION|V_VERSION,"getProtocol")=>self.field(this,"protocol"),
            (B_VERSION,"setProtocol")=>{self.put(this,"protocol",first()?)?;Null}
            (B_VERSION|B_SAMPLE,"setName")=>{self.put(this,"name",first()?)?;Null}
            (B_PLAYERS|V_PLAYERS,"<init>")=>{
                let bungee=m.class==B_PLAYERS;
                self.put(this,"max",arg(args,usize::from(!bungee))?)?;
                self.put(this,"online",arg(args,usize::from(bungee))?)?;
                self.put(this,"sample",arg(args,2)?)?;
                Null
            }
            (B_PLAYERS|V_PLAYERS,"getOnline")=>self.field(this,"online"),
            (B_PLAYERS|V_PLAYERS,"getMax")=>self.field(this,"max"),
            (B_PLAYERS|V_PLAYERS,"getSample")=>self.field(this,"sample"),
            (B_PLAYERS,"setMax"|"setOnline"|"setSample")=>{
                self.put(this,match m.name{"setMax"=>"max","setOnline"=>"online",_=>"sample"},first()?)?;
                Null
            }
            (B_SAMPLE|V_SAMPLE,"<init>")=>{
                self.put(this,"name",first()?)?;
                self.ping_sample_id(this,arg(args,1)?)?;
                Null
            }
            (B_SAMPLE,"setId"|"setUniqueId")=>{self.ping_sample_id(this,first()?)?;Null}
            (B_SAMPLE|V_SAMPLE,"getUniqueId"|"getId")=>{
                let uuid=self.field(this,"uuid");
                if m.result()=="Ljava/lang/String;"{self.string(calcite_java_core::uuid::uuid_to_string(self.id(uuid)?))?}else{uuid}
            }
            (V_PING,"asBuilder")=>self.copy_ping(this,BUILDER)?,
            (BUILDER,"description"|"version"|"favicon"|"clearFavicon")=>{
                let key=if m.name=="clearFavicon"{"favicon"}else{m.name};
                self.put(this,key,args.first().copied().unwrap_or_default())?;
                this
            }
            (BUILDER,"nullPlayers")=>{self.put(this,"hidden",true.into())?;this}
            (BUILDER,"onlinePlayers"|"maximumPlayers")=>{
                self.put(this,"hidden",false.into())?;
                self.put(self.field(this,"players"),if m.name=="onlinePlayers"{"online"}else{"max"},first()?)?;
                this
            }
            (BUILDER,"getMaximumPlayers"|"getOnlinePlayers"|"getSamplePlayers")=>{
                let key=match m.name{"getMaximumPlayers"=>"max","getOnlinePlayers"=>"online",_=>"sample"};
                self.field(self.field(this,"players"),key)
            }
            (BUILDER,"clearSamplePlayers"|"samplePlayers")=>{
                let sample=self.field(self.field(this,"players"),"sample");
                if args.is_empty(){self.vm.heap.values_mut(sample)?.clear();}
                else{
                    let values=self.iterable_items(first()?)?;
                    self.vm.heap.reserve(values.len()*size_of::<Value>())?;
                    self.vm.heap.values_mut(sample)?.extend(values);
                }
                this
            }
            (BUILDER,"build")=>self.copy_ping(this,V_PING)?,
            (V_ICON|B_ICON,"create")=>{
                let icon=self.icon_data(first()?)?;
                self.allocate(m.class,Data::Text(icon))?
            }
            (V_ICON|B_ICON,"getBase64"|"getEncoded")=>self.string(self.text(this)?.to_owned())?,
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
