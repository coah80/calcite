use super::adventure::pointers::{POINTER,POINTERED};
use super::worlds::WORLD;
use super::inventory::book::{BOOK, BOOK_BUILDER};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::{Message,Sender,Title};

pub(super) const AUDIENCE:&str="net/kyori/adventure/audience/Audience";
pub(super) const FORWARDING:&str="net/kyori/adventure/audience/ForwardingAudience";
pub(super) const FORWARDING_SINGLE:&str="net/kyori/adventure/audience/ForwardingAudience$Single";
pub(super) const PLAYER_SPIGOT:&str="org/bukkit/entity/Player$Spigot";
pub(super) const SENDER_SPIGOT:&str="org/bukkit/command/CommandSender$Spigot";
const PROVIDER:&str="net/kyori/adventure/platform/AudienceProvider";
const BUNGEE_AUDIENCES:&str="net/kyori/adventure/platform/bungeecord/BungeeAudiences";
const BUKKIT_AUDIENCES:&str="net/kyori/adventure/platform/bukkit/BukkitAudiences";
const TITLE:&str="net/kyori/adventure/title/Title";
const TIMES:&str="net/kyori/adventure/title/Title$Times";

pub(super) fn applies(m:Member<'_>)->bool{
    matches!(m.class,BOOK|BOOK_BUILDER|PLAYER_SPIGOT|AUDIENCE|FORWARDING|FORWARDING_SINGLE|PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES|TITLE|TIMES)
        ||matches!(m.class,AUDIENCE|POINTERED)&&matches!(m.name,"get"|"getOrDefault"|"getOrDefaultFrom")
        ||matches!(m.name,"spigot"|"sendTitle"|"showTitle"|"hideTitle"|"clearTitle"|"openBook"|"stopSound"|"stopAllSounds"|"resetTitle"|"sendActionBar"|"showBossBar"|"hideBossBar"|"activeBossBars"|"sendMessage"|"sendRichMessage"|"sendRawMessage"|"sendPlainMessage"|"broadcastMessage"|"broadcast"|"showDialog"|"closeDialog")
}

impl Execution<'_>{
    fn audience_group(&mut self,filter:&str,arg:Value)->Result<Value>{
        let group=self.new_object(AUDIENCE)?;
        let name=self.string(filter)?;
        self.put(group,"filter",name)?;
        self.put(group,"value",arg)?;
        Ok(group)
    }

    pub(super) fn audience_members(&mut self,this:Value,server:bool)->Result<Option<Vec<Sender>>>{
        let mut result=Vec::new();
        if self.collect_audience_members(this,server,0,&mut result)?{
            Ok(Some(result))
        }else{
            Ok(None)
        }
    }

    fn collect_audience_members(&mut self,this:Value,server:bool,depth:usize,result:&mut Vec<Sender>)->Result<bool>{
        if depth>=16{return Ok(true);}
        let this=if matches!(self.vm.heap.class(this).ok(),Some(PLAYER_SPIGOT|SENDER_SPIGOT)){self.field(this,"sender")}else{this};
        if let Some(sender)=self.as_sender(this){
            if !result.contains(&sender){result.push(sender);}
            return Ok(true);
        }
        let ty=self.vm.heap.class(this).unwrap_or_default();
        let world=if ty==WORLD{Some(self.level_index(this)?)}else{None};
        let (mode,filter)=if ty==AUDIENCE{
            (self.text(self.field(this,"filter"))?.to_owned(),self.field(this,"value"))
        }else if world.is_some(){("world".into(),Value::Null)}
        else if server{("all".into(),Value::Null)}
        else if self.is_instance(this,FORWARDING_SINGLE)?{
            let target=self.virtual_call(this,"audience","()Lnet/kyori/adventure/audience/Audience;",&[])?;
            if target!=Value::Null&&target!=this{
                self.collect_audience_members(target,false,depth+1,result)?;
            }
            return Ok(true);
        }else if self.is_instance(this,FORWARDING)?{
            let items=self.virtual_call(this,"audiences","()Ljava/lang/Iterable;",&[])?;
            if items!=Value::Null{
                for target in self.iterable_items(items)?{
                    if target!=Value::Null&&target!=this{
                        self.collect_audience_members(target,false,depth+1,result)?;
                    }
                }
            }
            return Ok(true);
        }else{return Ok(false);};
        match mode.as_str(){
            "empty"=>return Ok(true),
            "group"=>{
                for value in self.iterable_items(filter)? {
                    self.collect_audience_members(value,false,depth+1,result)?;
                }
                return Ok(true);
            }
            "all"=>if !result.contains(&Sender::Console){result.push(Sender::Console);}
            _=>()
        }
        for id in self.server()?.online(){
            let server=self.server()?;
            let sender=Sender::Player(id);
            let matches=match mode.as_str(){
                "world"=>server.location(id).is_some_and(|loc|{
                    if let Some(level)=world{return loc.world==level;}
                    server.world(loc.world).is_some_and(|w|self.text(filter).is_ok_and(|key|key==w.key||key==w.name))
                }),
                "permission"=>self.allowed(sender,&self.text(filter)?.to_owned())?,
                "player"=>self.id(filter)?==id,
                _=>true
            };
            if matches&&!result.contains(&sender){result.push(sender);}
        }
        Ok(true)
    }

    fn title_value(&mut self,name:&str,args:&[Value])->Result<Title>{
        if matches!(name,"clearTitle"|"hideTitle"|"resetTitle"){return Ok(Title::Clear{reset:name=="resetTitle"});}
        let (title,subtitle,times)=if name=="showTitle"{
            let object=arg(args,0)?;
            let animation=self.field(object,"times");
            let times=if animation==Value::Null{None}else{
                let mut values=[0;3];
                for (i,property) in ["fadeIn","stay","fadeOut"].into_iter().enumerate(){
                    let duration=self.field(animation,property);
                    let millis=self.virtual_call(duration,"toMillis","()J",&[])?.long()?;
                    values[i]=(millis/50).clamp(0,i64::from(i32::MAX)) as i32;
                }
                Some(values)
            };
            (self.field(object,"title"),self.field(object,"subtitle"),times)
        }else{
            let times=if args.len()==5{Some([args[2].int()?,args[3].int()?,args[4].int()?])}else{None};
            (arg(args,0)?,arg(args,1)?,times)
        };
        Ok(Title::Show{
            title:(title!=Value::Null).then(||self.message(title)).transpose()?,
            subtitle:(subtitle!=Value::Null).then(||self.message(subtitle)).transpose()?,
            times,
        })
    }

    fn sender_pointer(&mut self,this:Value,pointer:Value)->Result<Value>{
        let Some(sender)=self.as_sender(this) else{return Ok(Value::Null)};
        let key=self.text(self.field(pointer,"key"))?.to_owned();
        Ok(match (sender,key.as_str()){
            (Sender::Player(_),"adventure:uuid")=>self.virtual_call(this,"getUniqueId","()Ljava/util/UUID;",&[])?,
            (_,"adventure:name")=>self.virtual_call(this,"getName","()Ljava/lang/String;",&[])?,
            (_,"adventure:display_name")=>self.virtual_call(this,"name","()Lnet/kyori/adventure/text/Component;",&[])?,
            _=>Value::Null,
        })
    }

    pub(super) fn audience_api(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (BOOK | BOOK_BUILDER, _) => return self.adventure_book(m, this, args),
            (_, "openBook") => {
                let Some(recipients) = self.audience_members(this, server)? else { return Ok(None) };
                let book = self.book_to_open(first()?)?;
                for recipient in recipients {
                    if let Sender::Player(id) = recipient && !self.server()?.open_book(id, &book) {
                        return Err(Fault::new("java/lang/IllegalStateException", "book could not be opened"));
                    }
                }
                Null
            }
            (PLAYER_SPIGOT,"getLocale")=>self.virtual_call(self.field(this,"sender"),"getLocale","()Ljava/lang/String;",&[])?,
            (_,"spigot") if self.as_sender(this).is_some()=>{
                let kind=if matches!(self.as_sender(this),Some(Sender::Player(_))){PLAYER_SPIGOT}else{SENDER_SPIGOT};
                let value=self.new_object(kind)?;
                self.put(value,"sender",this)?;
                value
            }
            (BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"create")=>{
                let provider=self.new_object(m.class)?;
                self.put(provider,"plugin",first()?)?;
                provider
            }
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"close")=>{self.put(this,"closed",true.into())?;Null}
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,_) if self.field(this,"closed").truth()=>return Err(Fault::new("java/lang/IllegalStateException","audience provider closed")),
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"sender")=>first()?,
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"player") if self.as_sender(first()?).is_some()=>first()?,
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"console")=>self.sender(Sender::Console)?,
            (PROVIDER|BUKKIT_AUDIENCES|BUNGEE_AUDIENCES,"all"|"players"|"permission"|"player"|"world")=>self.audience_group(m.name,args.first().copied().unwrap_or(Null))?,
            (AUDIENCE,"empty")=>self.audience_group("empty",Null)?,
            (AUDIENCE|POINTERED,"get"|"getOrDefault"|"getOrDefaultFrom") if self.vm.heap.class(first()?).ok()==Some(POINTER)=>{
                let value=self.sender_pointer(this,first()?)?;
                self.pointer_result(m.name,value,args)?
            }
            (AUDIENCE,"audience")=>{
                let members=self.iterable_items(first()?)?;
                let list=self.list(members)?;
                self.audience_group("group",list)?
            }
            (TITLE,"title") if this==Null=>{
                let title=self.new_object(TITLE)?;
                self.put(title,"title",first()?)?;
                self.put(title,"subtitle",arg(args,1)?)?;
                self.put(title,"times",args.get(2).copied().unwrap_or(Null))?;
                title
            }
            (TIMES,"times"|"of")=>{
                let times=self.new_object(TIMES)?;
                for (i,key) in ["fadeIn","stay","fadeOut"].into_iter().enumerate(){self.put(times,key,arg(args,i)?)?;}
                times
            }
            (TITLE,"title"|"subtitle"|"times")|(TIMES,"fadeIn"|"fadeOut"|"stay")=>self.field(this,m.name),
            (_,"showBossBar"|"hideBossBar"|"activeBossBars")=>{
                let Some(recipients)=self.audience_members(this,server)? else{return Ok(None);};
                self.audience_bars(recipients,m.name,args)?
            }
            (_,"stopSound"|"stopAllSounds")=>{
                let (name,source)=self.sound_stop(args)?;
                let stop = |exec: &Self, id| {
                    exec.server()?.stop_sound(id, name.as_deref(), source).then_some(())
                        .ok_or_else(|| Fault::new("java/lang/IllegalStateException", "sound stop failed"))
                };
                if self.is_entity_class(self.vm.heap.class(this).unwrap_or_default()) {
                    stop(self, self.id(this)?)?;
                } else if let Some(recipients) = self.audience_members(this, server)? {
                    for recipient in recipients {
                        if let Sender::Player(id) = recipient { stop(self, id)?; }
                    }
                } else { return Ok(None) }
                Null
            }
            (_,"showTitle"|"sendTitle"|"clearTitle"|"resetTitle"|"hideTitle")=>{
                let Some(recipients)=self.audience_members(this,server)? else{return Ok(None);};
                let title=self.title_value(m.name,args)?;
                for recipient in recipients{
                    if let Sender::Player(id)=recipient{self.server()?.send_title(id,&title);}
                }
                Null
            }
            (_,"showDialog")=>{
                let Some(recipients)=self.audience_members(this,server)? else{return Ok(None);};
                let dialog=self.dialog_to_nbt(first()?)?;
                self.charge(recipients.len())?;
                for recipient in recipients{
                    if let Sender::Player(id)=recipient{self.server()?.show_dialog(id,&dialog);}
                }
                Null
            }
            (_,"closeDialog")=>{
                let Some(recipients)=self.audience_members(this,server)? else{return Ok(None);};
                self.charge(recipients.len())?;
                for recipient in recipients{
                    if let Sender::Player(id)=recipient{self.server()?.clear_dialog(id);}
                }
                Null
            }
            (_,"sendMessage"|"sendActionBar"|"sendRawMessage"|"sendRichMessage"|"sendPlainMessage"|"broadcast"|"broadcastMessage")=>{
                let Some(mut recipients)=self.audience_members(this,server)? else{return Ok(None);};
                if m.name=="broadcast"&&let Some(&permission)=args.get(1){
                    let permission=self.text(permission)?.to_owned();
                    let mut allowed=Vec::new();
                    for sender in recipients{
                        if self.allowed(sender,&permission)?{allowed.push(sender);}
                    }
                    recipients=allowed;
                }
                let bungee=m.descriptor.contains("Lnet/md_5/bungee/api/chat/BaseComponent;");
                let overlay=m.name=="sendActionBar"||bungee&&args.iter().any(|&v|self.text(v).ok()==Some("ACTION_BAR"));
                if overlay&&server{recipients.retain(|s|matches!(s,Sender::Player(_)));}
                let skip=m.descriptor.starts_with("(Ljava/util/UUID;")||m.descriptor.starts_with("(Lnet/kyori/adventure/identity/");
                if bungee{
                    let source=args.last().copied().ok_or_else(Fault::null)?;
                    let message=self.join_messages(&[source])?;
                    self.charge(recipients.len())?;
                    for sender in recipients{self.deliver_rich(sender,&message,overlay)?;}
                    return Ok(Some(Null));
                }
                let source=arg(args,usize::from(skip))?;
                let messages=self.vm.heap.values(source).map_or_else(|_|vec![source],std::borrow::Cow::into_owned);
                for value in messages{
                    let message=match m.name{
                        "sendRichMessage"=>self.mini_message(&self.text(value)?.to_owned(),&args[1..])?,
                        "sendPlainMessage"=>Message::literal(self.text(value)?),
                        _=>self.message(value)?
                    };
                    self.charge(recipients.len())?;
                    let consumer=self.field(this,"consumer");
                    if consumer!=Null{
                        let component=self.component(message)?;
                        self.virtual_call(consumer,"accept","(Ljava/lang/Object;)V",&[component])?;
                    }else{
                        for &recipient in &recipients{self.deliver_rich(recipient,&message,overlay)?;}
                    }
                }
                if m.result()=="I"{Value::Int(recipients.iter().filter(|s|matches!(s,Sender::Player(_))).count() as i32)}else{Null}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
