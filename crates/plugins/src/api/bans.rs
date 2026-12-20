use crate::{AdminList,Ban,Message};
use super::location::illegal;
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

    fn ip_target(&self,target:Value)->Result<String>{
        let ip=self.field(target,"ip");
        self.text(if ip==Value::Null{target}else{ip})?.parse::<std::net::IpAddr>()
            .map(|addr|addr.to_canonical().to_string()).map_err(|_|illegal("invalid IP address"))
    }

    fn store_ban(&mut self,id:Option<u128>,ban:Ban)->Result<()>{
        if let Some(id)=id {self.server_mut()?.ban(id,ban);}else{self.server_mut()?.ban_ip(ban);}
        Ok(())
    }

    fn pardon_target(&mut self,id:Option<u128>,name:&str)->Result<()>{
        if let Some(id)=id {self.server_mut()?.pardon(id);}else{self.server_mut()?.pardon_ip(name);}
        Ok(())
    }

    fn ban_object(&mut self,id:Option<u128>,ban:Ban)->Result<Value>{
        let entry=self.new_object(ENTRY)?;
        let uuid=match id{Some(id)=>self.uuid(id)?,None=>Value::Null};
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

    fn entry_ban(&mut self,entry:Value)->Result<(Option<u128>,Ban)>{
        let id=self.id(self.field(entry,"id")).ok();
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
        match m.name {
            "getOperators"|"getWhitelistedPlayers"|"getBannedPlayers"=>{
                let list=match m.name {
                    "getOperators"=>AdminList::Operators,"getWhitelistedPlayers"=>AdminList::Whitelist,
                    _=>AdminList::Banned,
                };
                let entries=self.server()?.admin_profiles(list).into_iter()
                    .map(|(id,name)|self.offline_profile(id,Some(name))).collect::<Result<_>>()?;
                return self.set(entries).map(Some);
            }
            "getIPBans"=>{
                let entries=self.server()?.ip_bans().into_iter().map(|ban|self.string(ban.name)).collect::<Result<_>>()?;
                return self.set(entries).map(Some);
            }
            "banIP"|"unbanIP"=>{
                let name=self.ip_target(first()?)?;
                if m.name=="banIP" {
                    self.server_mut()?.ban_ip(Ban{name,created:now(),source:None,reason:None,expires:None});
                }else{self.server_mut()?.pardon_ip(&name);}
                return Ok(Some(Null));
            }
            _=>{}
        }
        let class=self.vm.heap.class(this)?;
        if class==ENTRY{
            return Ok(Some(match m.name{
                "getTarget"=>self.field(this,"name"),
                "getBanTarget"=>{
                    let (uuid,name)=(self.field(this,"id"),self.field(this,"name"));
                    if uuid==Null {
                        let ip=self.ip_target(name)?.parse().map_err(|_|illegal("invalid IP address"))?;
                        let socket=self.socket_address(std::net::SocketAddr::new(ip,0))?;
                        self.field(socket,"host")
                    }else{self.new_profile(uuid,name)?}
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
                    self.store_ban(id,ban)?;
                    Null
                }
                "remove"=>{
                    let (id,ban)=self.entry_ban(this)?;
                    self.pardon_target(id,&ban.name)?;
                    Null
                }
                _=>return Ok(None),
            }));
        }
        let ip=class==IP_LIST;
        if matches!(m.name,"getEntries"|"getBanEntries") {
            let entries=if ip {
                self.server()?.ip_bans().into_iter().map(|ban|self.ban_object(None,ban)).collect::<Result<_>>()?
            }else{
                let mut entries=Vec::new();
                for (id,_) in self.server()?.admin_profiles(AdminList::Banned) {
                    if let Some(ban)=self.server()?.ban_entry(id){entries.push(self.ban_object(Some(id),ban)?);}
                }
                entries
            };
            return self.set(entries).map(Some);
        }
        let player=matches!(m.name,"ban"|"banIp");
        let (id,name)=if m.name=="banIp" {
            let addr=self.server()?.client_address(self.id(this)?).ok_or_else(||illegal("player is offline"))?;
            (None,addr.ip().to_canonical().to_string())
        }else if ip { (None,self.ip_target(first()?)?) }
        else if let Some((id,name))=self.ban_target(if player{this}else{first()?})? { (Some(id),name) }
        else {return Ok(Some(if m.name=="isBanned"{false.into()}else{Null}));};
        Ok(Some(match m.name {
            "isBanned"|"getBanEntry"=>{
                let entry=if let Some(id)=id {self.server()?.ban_entry(id)}
                    else{self.server()?.ip_ban(&name)};
                if m.name=="isBanned" {entry.is_some().into()}
                else if let Some(ban)=entry{self.ban_object(id,ban)?}else{Null}
            }
            "addBan"|"ban"|"banIp"=>{
                let start=usize::from(!player);
                let reason=self.nullable_string(arg(args,start)?)?;
                let ban=Ban{name,created:now(),source:self.nullable_string(arg(args,start+2)?)?,
                    expires:self.ban_expiry(m,arg(args,start+1)?)?,reason};
                self.store_ban(id,ban.clone())?;
                if player && args.get(3).is_some_and(|v|v.truth()) {
                    let reason=Message::legacy(ban.reason.as_deref().unwrap_or("Banned by an operator."),'§');
                    let player=self.id(this)?;
                    self.server_mut()?.kick_player(player,&reason);
                }
                self.ban_object(id,ban)?
            }
            "pardon"=>{self.pardon_target(id,&name)?;Null}
            _=>return Ok(None),
        }))
    }
}
