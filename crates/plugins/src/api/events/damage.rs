use crate::{Damage,DamageOrigin,HitStyle,Plugins,Server};
use crate::combat::Hit;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::Change;

pub(super) const DAMAGE:&str="org/bukkit/event/entity/EntityDamageEvent";
pub(super) const BY_ENTITY:&str="org/bukkit/event/entity/EntityDamageByEntityEvent";
pub(super) const BY_BLOCK:&str="org/bukkit/event/entity/EntityDamageByBlockEvent";
const CAUSE:&str="org/bukkit/event/entity/EntityDamageEvent$DamageCause";

fn cause(source:DamageOrigin,style:HitStyle)->&'static str{
    match style{
        HitStyle::Sweep=>return "ENTITY_SWEEP_ATTACK",
        HitStyle::Poison=>return "POISON",
        _=>{}
    }
    match source.kind.strip_prefix("minecraft:").unwrap_or(source.kind){
        "generic_kill"=>"KILL",
        "outside_border"=>"WORLD_BORDER",
        "cactus"|"sweet_berry_bush"|"stalagmite"|"sulfur_cube_hot"=>"CONTACT",
        "player_attack"|"mob_attack"|"mob_attack_no_aggro"|"mace_smash"|"sting"|"spear"=>"ENTITY_ATTACK",
        "arrow"|"trident"|"thrown"|"mob_projectile"|"fireball"|"unattributed_fireball"|"wither_skull"|"wind_charge"|"spit"=>"PROJECTILE",
        "in_wall"=>"SUFFOCATION",
        "fall"|"ender_pearl"=>"FALL",
        "in_fire"=>"FIRE",
        "on_fire"=>"FIRE_TICK",
        "lava"=>"LAVA",
        "drown"=>"DROWNING",
        "explosion" if source.direct.is_none()=>"BLOCK_EXPLOSION",
        "bad_respawn_point"=>"BLOCK_EXPLOSION",
        "player_explosion"|"explosion"|"fireworks"=>"ENTITY_EXPLOSION",
        "out_of_world"=>"VOID",
        "lightning_bolt"=>"LIGHTNING",
        "starve"=>"STARVATION",
        "magic"|"indirect_magic"=>"MAGIC",
        "wither"=>"WITHER",
        "falling_block"|"falling_anvil"|"falling_stalactite"=>"FALLING_BLOCK",
        "thorns"=>"THORNS",
        "dragon_breath"=>"DRAGON_BREATH",
        "fly_into_wall"=>"FLY_INTO_WALL",
        "hot_floor"=>"HOT_FLOOR",
        "campfire"=>"CAMPFIRE",
        "cramming"=>"CRAMMING",
        "dry_out"=>"DRYOUT",
        "freeze"=>"FREEZE",
        "sonic_boom"=>"SONIC_BOOM",
        _=>"CUSTOM",
    }
}

fn event_type(source:DamageOrigin)->&'static str{
    if source.direct.is_some()||source.causing.is_some(){BY_ENTITY}
    else if source.block.is_some()||matches!(source.kind,"minecraft:lava"|"minecraft:bad_respawn_point"|"minecraft:explosion"|"minecraft:out_of_world"){BY_BLOCK}
    else{DAMAGE}
}

fn invalid(reason:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",reason)}

impl Plugins{
    pub fn damage_event(&mut self,server:&mut dyn Server,target:u128,source:DamageOrigin,damage:Damage,style:HitStyle)->Change<Damage>{
        self.event(server,event_type(source),|exec,event|exec.notify_damage(event,target,source,damage,style))
    }
}

impl Execution<'_>{
    fn notify_damage(&mut self,event:Value,target:u128,source:DamageOrigin,damage:Damage,style:HitStyle)->Result<Change<Damage>>{
        let victim=self.entity_value(target)?;
        if victim==Value::Null{return Ok(Change::Cancel);}
        let origin=self.damage_source(source)?;
        let cause=self.enum_value(CAUSE,cause(source,style))?;
        self.put(event,"entity",victim)?;
        self.put(event,"cause",cause)?;
        self.put(event,"damageSource",origin)?;
        self.put(event,"critical",(style==HitStyle::Critical).into())?;
        let direct=self.field(origin,"direct");
        let damager=if let Some((world,pos))=source.block{
            let world=self.world_value(world)?;
            let block=self.block_object(world,pos)?;
            let state=self.snapshot(block,crate::api::worlds::SNAPSHOT)?;
            self.put(event,"blockState",state)?;
            block
        }else if direct!=Value::Null{direct}else{self.field(origin,"causing")};
        self.put(event,"damager",damager)?;
        self.object_mut(event)?.data=Data::Hit(Box::new(Hit{target,source,damage,original:damage}));
        self.fire(event)?;
        if self.cancelled(event){return Ok(Change::Cancel);}
        self.vm.bindings.events.last_damage.insert(target,event);
        let hit=self.hit(event)?;
        if hit.damage==damage{Ok(Change::Keep)}else{Ok(Change::Replace(hit.damage))}
    }

    fn hit(&self,event:Value)->Result<Hit>{
        match &self.object(event)?.data{
            Data::Hit(hit)=>Ok(**hit),
            _=>Err(Fault::new("java/lang/IllegalStateException","damage event has no damage")),
        }
    }

    fn modifier(&self,value:Value,damage:&Damage)->Result<usize>{
        if value==Value::Null{return Err(Fault::null());}
        let ordinal=self.field(value,"ordinal").int()? as usize;
        if ordinal>=damage.values.len(){return Err(invalid("invalid damage modifier"));}
        Ok(ordinal)
    }

    fn construct_damage_event(&mut self,class:&str,event:Value,args:&[Value])->Result<()>{
        use Value::Null;
        let offset=usize::from(class!=DAMAGE);
        if offset!=0{self.put(event,"damager",arg(args,0)?)?;}
        let state=usize::from(class==BY_BLOCK&&args.get(1).is_some_and(|&v|v==Null||self.id(v).is_err()));
        if state==1{self.put(event,"blockState",arg(args,1)?)?;}
        let victim=arg(args,offset+state)?;
        let target=self.id(victim)?;
        let cause=arg(args,offset+state+1)?;
        self.put(event,"entity",victim)?;
        self.put(event,"cause",cause)?;
        let at=offset+state+2;
        let mut source=DamageOrigin::of("minecraft:generic");
        let provided=arg(args,at)?;
        let (origin,index)=if self.vm.heap.class(provided).ok()==Some(crate::api::damage::SOURCE){
            source=self.read_damage_source(provided)?;
            (provided,at+1)
        }else{
            if class==BY_ENTITY{
                source.direct=self.id(arg(args,0)?).ok();
                source.causing=source.direct;
            }
            (self.damage_source(source)?,at)
        };
        self.put(event,"damageSource",origin)?;
        let amount=arg(args,index)?;
        let mut damage=Damage::new(0.);
        if let Value::Double(n)=amount{damage.values[0]=Some(n);}
        else{
            for &(key,value) in self.pairs(amount)?{
                let index=self.modifier(key,&damage)?;
                damage.values[index]=Some(self.field(value,"value").number()?);
            }
            if let Some(&Value::Int(critical))=args.last(){self.put(event,"critical",Value::Int(critical))?;}
        }
        self.object_mut(event)?.data=Data::Hit(Box::new(Hit{target,source,damage,original:damage}));
        Ok(())
    }

    pub(super) fn damage_event_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Double,Null};
        let value=match m.name{
            "<init>"=>{self.construct_damage_event(m.class,this,args)?;Null}
            "getDamager"=>self.field(this,"damager"),
            "getDamagerBlockState"=>self.field(this,"blockState"),
            "getCause"=>self.field(this,"cause"),
            "getDamageSource"=>self.field(this,"damageSource"),
            "isCritical"=>self.field(this,"critical").truth().into(),
            "getFinalDamage"=>Double(self.hit(this)?.damage.total()),
            "getOriginalDamage"|"getDamage"|"isApplicable"=>{
                let hit=self.hit(this)?;
                let index=match args.first(){Some(&v)=>self.modifier(v,&hit.damage)?,None=>0};
                match m.name{
                    "getOriginalDamage"=>Double(hit.original.values[index].unwrap_or_default()),
                    "isApplicable"=>hit.damage.values[index].is_some().into(),
                    _=>Double(hit.damage.values[index].unwrap_or_default()),
                }
            }
            "setDamage"=>{
                let mut hit=self.hit(this)?;
                let n=args.last().ok_or_else(||Fault::missing(&m))?.double()?;
                if !n.is_finite(){return Err(invalid("damage must be finite"));}
                if args.len()==1{
                    let base=n.clamp(0.,f64::from(f32::MAX)) as f32;
                    let old=self.server_mut()?.preview_damage(hit.target,hit.source,hit.damage.base());
                    let new=self.server_mut()?.preview_damage(hit.target,hit.source,base);
                    hit.damage.rescale(&old,&new);
                    hit.damage.values[0]=Some(f64::from(base));
                }else{
                    let index=self.modifier(arg(args,0)?,&hit.damage)?;
                    if hit.damage.values[index].is_none(){
                        return Err(Fault::new("java/lang/UnsupportedOperationException","damage modifier is not applicable"));
                    }
                    hit.damage.change(index,n.clamp(-f64::from(f32::MAX),f64::from(f32::MAX)));
                }
                self.object_mut(this)?.data=Data::Hit(Box::new(hit));
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn entity_combat_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let Ok(id)=self.id(this)else{return Ok(None)};
        let value=match m.name{
            "getHealth"|"getMaxHealth"|"getAbsorptionAmount"=>{
                let Some(health)=self.server()?.health(id)else{return Ok(None);};
                let number=match m.name{
                    "getMaxHealth"=>health.maximum,
                    "getAbsorptionAmount"=>health.absorption,
                    _=>health.current,
                };
                if m.result()=="F"{Value::Float(number)}else{Value::Double(number.into())}
            }
            "setHealth"|"setAbsorptionAmount"=>{
                let Some(health)=self.server()?.health(id)else{return Ok(None);};
                let n=arg(args,0)?.number()? as f32;
                if !n.is_finite()||n<0.||m.name=="setHealth"&&n>health.maximum{return Err(invalid("health outside valid range"));}
                let change=if m.name=="setHealth"{crate::HealthChange::Current(n)}else{crate::HealthChange::Absorption(n)};
                if !self.server_mut()?.set_health(id,change){return Err(invalid("could not set health"));}
                Null
            }
            "setMaxHealth"|"resetMaxHealth"=>{
                let key=calcite_data::attribute_id("minecraft:max_health").ok_or_else(||invalid("missing max health attribute"))?;
                let attr=self.server()?.attribute(id,key).ok_or_else(||invalid("entity has no health"))?;
                let amount=if m.name=="resetMaxHealth"{attr.default}else{arg(args,0)?.number()?};
                if amount<=0.||!amount.is_finite()||!self.server_mut()?.change_attribute(id,key,crate::AttributeUpdate::Base(amount)){
                    return Err(invalid("invalid max health"));
                }
                if let Some(health)=self.server()?.health(id)&&health.current>health.maximum{
                    self.server_mut()?.set_health(id,crate::HealthChange::Current(health.maximum));
                }
                Null
            }
            "getKiller"=>if let Some(killer)=self.server()?.killer(id){self.entity_value(killer)?}else{Null},
            "getLastDamageCause"=>self.vm.bindings.events.last_damage.get(&id).copied().unwrap_or_default(),
            "setLastDamageCause"|"clearLastDamageCause"=>{
                let last=args.first().copied().unwrap_or(Null);
                if last==Null{self.vm.bindings.events.last_damage.remove(&id);}
                else{self.vm.bindings.events.last_damage.insert(id,last);}
                Null
            }
            "damage" if m.descriptor.starts_with("(D")=>{
                let amount=arg(args,0)?.double()? as f32;
                if !amount.is_finite()||amount<0.{return Err(invalid("invalid damage"));}
                let mut source=DamageOrigin::of("minecraft:generic");
                if let Some(&from)=args.get(1)&&from!=Null{
                    if self.vm.heap.class(from)?==crate::api::damage::SOURCE{
                        source=self.read_damage_source(from)?;
                    }else{
                        let attacker=self.id(from)?;
                        source.direct=Some(attacker);
                        source.causing=Some(attacker);
                        if let Some(entity)=self.server()?.entity(attacker){
                            source.kind=match entity.kind{
                                "minecraft:player"=>"minecraft:player_attack",
                                _ if entity.living=>"minecraft:mob_attack",
                                _=>"minecraft:thrown",
                            };
                        }
                    }
                }
                let mut damage=Damage::new(amount);
                if self.vm.listens(DAMAGE){
                    damage=self.server_mut()?.preview_damage(id,source,amount);
                    let event=self.new_object(event_type(source))?;
                    match self.notify_damage(event,id,source,damage,HitStyle::Normal)?{
                        Change::Cancel=>return Ok(Some(Null)),
                        Change::Replace(revised)=>damage=revised,
                        Change::Keep=>{}
                    }
                }
                self.server_mut()?.deal_damage(id,source,damage);
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
