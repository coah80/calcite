use crate::Ban;
use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

const LIST:&str="org/bukkit/craftbukkit/ban/CraftProfileBanList";
const IP_LIST:&str="org/bukkit/craftbukkit/ban/CraftIpBanList";
const ENTRY:&str="org/bukkit/craftbukkit/ban/CraftProfileBanEntry";
const DATE:&str="java/util/Date";

pub(super) fn native(class:&str)->bool{
    matches!(class,LIST|IP_LIST|ENTRY|"org/bukkit/BanList"|"org/bukkit/ban/ProfileBanList"|"org/bukkit/ban/IpBanList"|"org/bukkit/BanEntry")
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        "org/bukkit/BanList"=>matches!(name,LIST|IP_LIST),
        "org/bukkit/ban/ProfileBanList"=>name==LIST,
        "org/bukkit/ban/IpBanList"=>name==IP_LIST,
        "org/bukkit/BanEntry"=>name==ENTRY,
        _=>false
    }
}

fn now()->i64{
    jiff::Timestamp::now().as_millisecond()
}

impl Execution<'_>{
    fn nullable_string(&self,value:Value)->Result<Option<String>>{
        if value==Value::Null{Ok(None)}else{Ok(Some(self.text(value)?.to_owned()))}
    }

    fn ban_target(&mut self,target:Value)->Result<Option<(u128,String)>>{
        if target==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","ban target cannot be null"));}
        let (id,name)=if let Ok(id)=self.id(target){
            (id,None)
        }else if self.field(target,"uuid")!=Value::Null{
            (self.id(self.field(target,"uuid"))?,self.nullable_string(self.field(target,"name"))?)
        }else{
            let text=self.text(target)?.to_owned();
            match calcite_java_core::uuid::parse_uuid(&text){
                Ok(id)=>(id,None),
                Err(_)=>{
                    let Some(id)=self.server_mut()?.profile_id(&text,false) else{return Ok(None)};
                    (id,Some(text))
                }
            }
        };
        let name=match self.server_mut()?.profile_name(id){Some(known)=>known,None=>name.unwrap_or_default()};
        Ok(Some((id,name)))
    }

    fn ban_expiry(&mut self,m:Member<'_>,value:Value)->Result<Option<i64>>{
        if value==Value::Null{return Ok(None);}
        Ok(Some(if m.descriptor.contains("Ljava/time/Duration;"){
            now().saturating_add(self.virtual_call(value,"toMillis","()J",&[])?.long()?)
        }else if m.descriptor.contains("Ljava/time/Instant;"){
            self.virtual_call(value,"toEpochMilli","()J",&[])?.long()?
        }else{
            self.virtual_call(value,"getTime","()J",&[])?.long()?
        }))
    }

    fn ban_object(&mut self,id:u128,ban:Ban)->Result<Value>{
        let entry=self.new_object(ENTRY)?;
        let uuid=self.uuid(id)?;
        self.put(entry,"id",uuid)?;
        let name=self.string(ban.name)?;
        self.put(entry,"name",name)?;
        self.put(entry,"created",Value::Long(ban.created))?;
        let source=match ban.source{Some(source)=>self.string(source)?,None=>Value::Null};
        self.put(entry,"source",source)?;
        self.put(entry,"expires",ban.expires.map_or(Value::Null,Value::Long))?;
        let reason=match ban.reason{Some(reason)=>self.string(reason)?,None=>Value::Null};
        self.put(entry,"reason",reason)?;
        Ok(entry)
    }

    fn entry_ban(&mut self,entry:Value)->Result<(u128,Ban)>{
        let id=self.id(self.field(entry,"id"))?;
        Ok((id,Ban{
            name:self.text(self.field(entry,"name"))?.to_owned(),
            created:self.field(entry,"created").long()?,
            source:self.nullable_string(self.field(entry,"source"))?,
            expires:match self.field(entry,"expires"){Value::Long(expires)=>Some(expires),_=>None},
            reason:self.nullable_string(self.field(entry,"reason"))?,
        }))
    }

    pub(super) fn ban_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if m.name=="getBanList"{
            let kind=self.text(first()?)?.to_ascii_lowercase();
            return self.named(if kind.contains("ip"){IP_LIST}else{LIST},"bans").map(Some);
        }
        let class=self.vm.heap.class(this)?;
        if class==IP_LIST{
            return Err(Fault::new("java/lang/UnsupportedOperationException","IP ban lists are not available to plugins"));
        }
        if class==ENTRY{
            return Ok(Some(match m.name{
                "getTarget"=>self.field(this,"name"),
                "getBanTarget"=>{
                    let (uuid,name)=(self.field(this,"id"),self.field(this,"name"));
                    self.new_profile(uuid,name)?
                }
                "getCreated"=>self.date_value(DATE,self.field(this,"created").long()?)?,
                "getExpiration"=>match self.field(this,"expires"){Value::Long(expires)=>self.date_value(DATE,expires)?,_=>Null},
                "getSource"|"getReason"=>self.field(this,&m.name[3..].to_ascii_lowercase()),
                "setSource"|"setReason"=>{self.put(this,&m.name[3..].to_ascii_lowercase(),first()?)?;Null}
                "setCreated"=>{
                    let created=self.virtual_call(first()?,"getTime","()J",&[])?;
                    self.put(this,"created",created)?;
                    Null
                }
                "setExpiration"=>{
                    let expires=self.ban_expiry(m,first()?)?;
                    self.put(this,"expires",expires.map_or(Null,Value::Long))?;
                    Null
                }
                "save"=>{
                    let (id,ban)=self.entry_ban(this)?;
                    self.server_mut()?.ban(id,ban);
                    Null
                }
                "remove"=>{
                    let id=self.id(self.field(this,"id"))?;
                    self.server_mut()?.pardon(id);
                    Null
                }
                _=>return Ok(None),
            }));
        }
        let Some((id,name))=self.ban_target(first()?)? else{
            return Ok(Some(if m.name=="isBanned"{false.into()}else{Null}));
        };
        Ok(Some(match m.name{
            "isBanned"=>self.server()?.ban_entry(id).is_some().into(),
            "getBanEntry"=>match self.server()?.ban_entry(id){Some(ban)=>self.ban_object(id,ban)?,None=>Null},
            "addBan"=>{
                let ban=Ban{
                    name,
                    created:now(),
                    source:self.nullable_string(arg(args,3)?)?,
                    expires:self.ban_expiry(m,arg(args,2)?)?,
                    reason:self.nullable_string(arg(args,1)?)?,
                };
                self.server_mut()?.ban(id,ban.clone());
                self.ban_object(id,ban)?
            }
            "pardon"=>{self.server_mut()?.pardon(id);Null}
            _=>return Ok(None),
        }))
    }
}
