use std::collections::{HashMap,HashSet};

use crate::bossbars::{Bar,Handle,Update};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Message,Plugins,Sender};

pub(super) const BUKKIT:&str="org/bukkit/boss/BossBar";
pub(super) const KEYED:&str="org/bukkit/boss/KeyedBossBar";
const ADVENTURE:&str="net/kyori/adventure/bossbar/BossBar";
const LISTENER:&str="net/kyori/adventure/bossbar/BossBar$Listener";
const VIEWER:&str="net/kyori/adventure/bossbar/BossBarViewer";
const COLOR:&str="net/kyori/adventure/bossbar/BossBar$Color";
const OVERLAY:&str="net/kyori/adventure/bossbar/BossBar$Overlay";
const FLAG:&str="net/kyori/adventure/bossbar/BossBar$Flag";
const BAR_COLOR:&str="org/bukkit/boss/BarColor";
const STYLE:&str="org/bukkit/boss/BarStyle";
const BAR_FLAG:&str="org/bukkit/boss/BarFlag";

pub(super) fn native(class:&str)->bool{matches!(class,BUKKIT|KEYED|ADVENTURE|LISTENER|VIEWER)}

struct Active {
    owner:usize,
    viewers:HashSet<u128>,
    adventure:bool,
}

#[derive(Default)]
pub(super) struct Bars {
    active:HashMap<usize,Active>,
    keyed:HashMap<String,Value>,
}

impl Bars{
    pub(super) fn roots(&self,roots:&mut Vec<Value>){
        roots.extend(self.active.keys().copied().map(Value::Ref));
        roots.extend(self.keyed.values().copied());
    }

    pub(super) fn remove(&mut self,owner:usize){
        self.active.retain(|_,v|v.owner!=owner);
    }

    pub(super) fn disconnect(&mut self,uuid:u128){
        self.active.retain(|_,v|{v.viewers.remove(&uuid);!v.viewers.is_empty()});
    }
}

impl Plugins{
    pub fn bar_alive(&self,index:usize,owner:usize,uuid:u128)->bool{
        self.plugins.get(owner).is_some_and(|p|p.enabled)&&self.heap.object(Value::Ref(index)).is_ok_and(|obj|
            matches!(obj.class.as_ref(),BUKKIT|ADVENTURE)&&matches!(obj.data,Data::Id(id) if id==uuid))
    }
}

fn invalid(reason:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",reason)}
fn gone()->Fault{Fault::new("java/lang/IllegalStateException","boss bar has been removed")}

fn progress(value:Value)->Result<f32>{
    let progress=value.number()?;
    if !(0.0..=1.0).contains(&progress){return Err(invalid("boss bar progress must be between 0 and 1"));}
    Ok(progress as f32)
}

impl Execution<'_>{
    fn bar_ordinal(&self,ty:&str,value:Value)->Result<usize>{
        if self.vm.heap.class(value)?!=ty{return Err(invalid("invalid boss bar property"));}
        let index=self.field(value,"ordinal").int()? as usize;
        if !super::enums::variants(ty).is_some_and(|values|index<values.len()){return Err(invalid("invalid boss bar property"));}
        Ok(index)
    }

    fn bar_mask(&mut self,ty:&str,flags:Value)->Result<u8>{
        if self.vm.heap.class(flags)?==ty{return Ok(1<<self.bar_ordinal(ty,flags)?);}
        let mut bits=0;
        for flag in self.iterable_items(flags)?{bits|=1<<self.bar_ordinal(ty,flag)?;}
        Ok(bits)
    }

    fn bar_flags(&mut self,bits:u8)->Result<Value>{
        let flags=(0..3).filter(|&i|bits&(1<<i)!=0).map(|i|self.enum_at(FLAG,i)).collect::<Result<_>>()?;
        let set=self.set(flags)?;
        self.put(set,"immutable",true.into())?;
        Ok(set)
    }

    fn keyed_bar(&mut self,key:&str)->Result<Value>{
        let Some(bar)=self.server()?.read_bar(Handle::Keyed(key)) else{
            self.vm.bindings.bars.keyed.remove(key);
            return Ok(Value::Null);
        };
        if let Some(&value)=self.vm.bindings.bars.keyed.get(key)&&self.id(value)?==bar.uuid{return Ok(value);}
        let value=self.allocate(KEYED,Data::Id(bar.uuid))?;
        let key_obj=self.key(key)?;
        self.put(value,"key",key_obj)?;
        self.vm.bindings.bars.keyed.insert(key.to_owned(),value);
        Ok(value)
    }

    fn bar_handle<'s>(&self,this:Value,key:&'s Option<String>)->Result<Handle<'s>>{
        if let Some(key)=key{Ok(Handle::Keyed(key))}else{Ok(Handle::Transient(this.index()?))}
    }

    fn bar_create(&mut self,m:Member<'_>,args:&[Value])->Result<Value>{
        let adventure=m.class==ADVENTURE;
        let keyed=m.descriptor.starts_with("(Lorg/bukkit/NamespacedKey;");
        let key=if keyed{Some(self.text(arg(args,0)?)?.to_owned())}else{None};
        let args=&args[keyed as usize..];
        let title=arg(args,0)?;
        let name=if adventure{self.message(title)?}else{Message::legacy(self.text(title)?,'§')};
        let offset=1+usize::from(adventure);
        let color=self.bar_ordinal(if adventure{COLOR}else{BAR_COLOR},arg(args,offset)?)?;
        let overlay=self.bar_ordinal(if adventure{OVERLAY}else{STYLE},arg(args,offset+1)?)?;
        let flags=if let Some(&flags)=args.get(offset+2){self.bar_mask(if adventure{FLAG}else{BAR_FLAG},flags)?}else{0};
        let progress=if adventure{progress(arg(args,1)?)?}else{1.0};
        let uuid=calcite_java_core::uuid::random_uuid().map_err(|e|Fault::invalid(e.to_string()))?;
        let bar=Bar{uuid,name,progress,color,overlay,flags,visible:true,viewers:Vec::new()};
        let value=if keyed{Value::Null}else{self.allocate(if adventure{ADVENTURE}else{BUKKIT},Data::Id(uuid))?};
        let handle=self.bar_handle(value,&key)?;
        let owner=self.principal;
        if value!=Value::Null{self.put(value,"creator",Value::Int(owner as i32))?;}
        if !self.server_mut()?.create_bar(handle,owner,bar){return Err(invalid("invalid or duplicate boss bar"));}
        if let Some(key)=key{self.keyed_bar(&key)}else{Ok(value)}
    }

    fn bar_viewer(&mut self,this:Value,handle:Handle<'_>,uuid:u128,show:bool)->Result<()>{
        let change=if show{Update::Add(uuid)}else{Update::Remove(uuid)};
        if !self.server_mut()?.update_bar(handle,change){return Err(invalid("boss bar viewer is offline"));}
        if let Handle::Transient(index)=handle{
            let adventure=self.vm.heap.class(this)?==ADVENTURE;
            let owner=self.field(this,"creator").int().map_or(self.principal,|n|n as usize);
            let tracked=&mut self.vm.bindings.bars.active;
            if show{
                tracked.entry(index).or_insert_with(||Active{owner,adventure,viewers:HashSet::new()}).viewers.insert(uuid);
            }else if let Some(active)=tracked.get_mut(&index){
                active.viewers.remove(&uuid);
                if active.viewers.is_empty(){tracked.remove(&index);}
            }
        }
        Ok(())
    }

    pub(super) fn audience_bars(&mut self,recipients:Vec<Sender>,name:&str,args:&[Value])->Result<Value>{
        let players=recipients.into_iter().filter_map(|s|match s{Sender::Player(id)=>Some(id),_=>None});
        if name=="activeBossBars"{
            let viewers=players.collect::<HashSet<_>>();
            let bars=self.vm.bindings.bars.active.iter().filter(|(_,active)|active.adventure&&!active.viewers.is_disjoint(&viewers)).map(|(&i,_)|Value::Ref(i)).collect();
            let result=self.list(bars)?;
            self.put(result,"immutable",true.into())?;
            return Ok(result);
        }
        let bar=arg(args,0)?;
        if self.vm.heap.class(bar)?!=ADVENTURE{return Err(invalid("expected an Adventure boss bar"));}
        let handle=Handle::Transient(bar.index()?);
        for id in players{self.bar_viewer(bar,handle,id,name=="showBossBar")?;}
        Ok(Value::Null)
    }

    fn bar_listeners(&mut self,this:Value,update:&Update,old:&Bar)->Result<()>{
        let listeners=self.field(this,"listeners");
        if listeners==Value::Null{return Ok(());}
        let (name,desc,a,b)=match update{
            Update::Name(name) if old.name!=*name=>("bossBarNameChanged","(Lnet/kyori/adventure/bossbar/BossBar;Lnet/kyori/adventure/text/Component;Lnet/kyori/adventure/text/Component;)V",self.component(old.name.clone())?,self.component(name.clone())?),
            Update::Progress(value) if old.progress!=*value=>("bossBarProgressChanged","(Lnet/kyori/adventure/bossbar/BossBar;FF)V",Value::Float(old.progress),Value::Float(*value)),
            Update::Color(value) if old.color!=*value=>("bossBarColorChanged","(Lnet/kyori/adventure/bossbar/BossBar;Lnet/kyori/adventure/bossbar/BossBar$Color;Lnet/kyori/adventure/bossbar/BossBar$Color;)V",self.enum_at(COLOR,old.color as i32)?,self.enum_at(COLOR,*value as i32)?),
            Update::Overlay(value) if old.overlay!=*value=>("bossBarOverlayChanged","(Lnet/kyori/adventure/bossbar/BossBar;Lnet/kyori/adventure/bossbar/BossBar$Overlay;Lnet/kyori/adventure/bossbar/BossBar$Overlay;)V",self.enum_at(OVERLAY,old.overlay as i32)?,self.enum_at(OVERLAY,*value as i32)?),
            Update::Flags(value) if old.flags!=*value=>("bossBarFlagsChanged","(Lnet/kyori/adventure/bossbar/BossBar;Ljava/util/Set;Ljava/util/Set;)V",self.bar_flags(*value&!old.flags)?,self.bar_flags(old.flags&!*value)?),
            _=>return Ok(()),
        };
        for listener in self.vm.heap.values(listeners)?.to_vec(){
            if self.override_call(listener,name,desc,&[this,a,b])?.is_none()&&name=="bossBarProgressChanged"{
                self.override_call(listener,"bossBarPercentChanged",desc,&[this,a,b])?;
            }
        }
        Ok(())
    }

    pub(super) fn boss_bar_api(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        if server{
            return Ok(Some(match m.name{
                "createBossBar"=>self.bar_create(m,args)?,
                "getBossBar"=>{
                    let key=self.text(first()?)?.to_owned();
                    self.keyed_bar(&key)?
                }
                "getBossBars"=>{
                    let mut bars=Vec::new();
                    for key in self.server()?.bar_ids(){
                        let value=self.keyed_bar(&key)?;
                        if value!=Null{bars.push(value);}
                    }
                    self.iterator_of(bars)?
                }
                "removeBossBar"=>{
                    let key=self.text(first()?)?.to_owned();
                    self.vm.bindings.bars.keyed.remove(&key);
                    self.server_mut()?.remove_bar(&key).into()
                }
                _=>return Ok(None),
            }));
        }
        if m.class==ADVENTURE&&m.name=="bossBar"&&this==Null{return self.bar_create(m,args).map(Some);}
        if m.class==LISTENER&&m.name.starts_with("bossBar"){return Ok(Some(Null));}
        let class=self.vm.heap.class(this).unwrap_or_default();
        if !matches!(class,ADVENTURE|BUKKIT|KEYED){return Ok(None);}
        let adventure=class==ADVENTURE;
        let output=if adventure{this}else{Null};
        let key_value=self.field(this,"key");
        if m.name=="getKey"{return Ok(Some(key_value));}
        let key=if key_value!=Null{Some(self.text(key_value)?.to_owned())}else{None};
        let handle=self.bar_handle(this,&key)?;
        let id=self.id(this)?;
        let bar=self.server()?.read_bar(handle).filter(|bar|bar.uuid==id).ok_or_else(gone)?;
        let color=if adventure{COLOR}else{BAR_COLOR};
        let style=if adventure{OVERLAY}else{STYLE};
        let flag=if adventure{FLAG}else{BAR_FLAG};
        let update=match m.name{
            "getTitle"=>return self.string(bar.name.serialize_legacy('§',true,true)).map(Some),
            "name" if args.is_empty()=>return self.component(bar.name).map(Some),
            "getProgress"=>return Ok(Some(Value::Double(f64::from(bar.progress)))),
            "progress"|"percent" if args.is_empty()=>return Ok(Some(Value::Float(bar.progress))),
            "getColor"|"color" if args.is_empty()=>return self.enum_at(color,bar.color as i32).map(Some),
            "getStyle"|"overlay" if args.is_empty()=>return self.enum_at(style,bar.overlay as i32).map(Some),
            "isVisible"=>return Ok(Some(bar.visible.into())),
            "hasFlag"=>return Ok(Some((bar.flags&self.bar_mask(flag,first()?)?!=0).into())),
            "flags" if args.is_empty()=>return self.bar_flags(bar.flags).map(Some),
            "getPlayers"|"viewers"=>{
                let members=bar.viewers.into_iter().map(|id|self.sender(Sender::Player(id))).collect::<Result<_>>()?;
                let viewers=self.list(members)?;
                self.put(viewers,"immutable",true.into())?;
                return Ok(Some(viewers));
            }
            "addPlayer"|"removePlayer"|"addViewer"|"removeViewer"=>{
                let Some(Sender::Player(uuid))=self.as_sender(first()?) else{return Err(invalid("expected a player"));};
                self.bar_viewer(this,handle,uuid,m.name.starts_with("add"))?;
                return Ok(Some(output));
            }
            "addListener"|"removeListener"=>{
                let mut listeners=self.field(this,"listeners");
                if listeners==Null{
                    listeners=self.list(Vec::new())?;
                    self.put(this,"listeners",listeners)?;
                }
                if m.name=="addListener"{self.add_element(listeners,first()?,false)?;}
                else{
                    let listener=first()?;
                    if let Some(i)=self.vm.heap.values(listeners)?.iter().position(|v|*v==listener){self.vm.heap.values_mut(listeners)?.remove(i);}
                }
                return Ok(Some(output));
            }
            "setTitle"=>Update::Name(Message::legacy(self.text(first()?)?,'§')),
            "name"=>Update::Name(self.message(first()?)?),
            "progress"|"percent"|"setProgress"=>Update::Progress(progress(first()?)?),
            "setColor"|"color"=>Update::Color(self.bar_ordinal(color,first()?)?),
            "setStyle"|"overlay"=>Update::Overlay(self.bar_ordinal(style,first()?)?),
            "setVisible"=>Update::Visible(first()?.truth()),
            "show"|"hide"=>Update::Visible(m.name=="show"),
            "removeAll"=>Update::Clear,
            "flags"=>Update::Flags(self.bar_mask(flag,first()?)?),
            "addFlag"|"addFlags"=>Update::Flags(bar.flags|self.bar_mask(flag,first()?)?),
            "removeFlag"|"removeFlags"=>Update::Flags(bar.flags&!self.bar_mask(flag,first()?)?),
            _=>return Ok(None),
        };
        let notify=if adventure&&self.field(this,"listeners")!=Null{Some(update.clone())}else{None};
        if !self.server_mut()?.update_bar(handle,update){return Err(gone());}
        if let Some(change)=notify{self.bar_listeners(this,&change,&bar)?;}
        if m.name=="removeAll"{
            self.vm.bindings.bars.active.remove(&this.index()?);
        }
        Ok(Some(output))
    }
}
