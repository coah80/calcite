use super::{PLAYER,profiles::OFFLINE,inventory::material_id};
use crate::{PlayerState,PlayerTime,PlayerUpdate};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const STAT:&str="org/bukkit/Statistic";
const STAT_TYPE:&str="org/bukkit/Statistic$Type";

fn stat_type(stat:&str)->(&'static str,&'static str){
    match stat{
        "MINE_BLOCK"=>("mined","BLOCK"),
        "CRAFT_ITEM"=>("crafted","ITEM"),
        "USE_ITEM"=>("used","ITEM"),
        "BREAK_ITEM"=>("broken","ITEM"),
        "PICKUP"=>("picked_up","ITEM"),
        "DROP"=>("dropped","ITEM"),
        "KILL_ENTITY"=>("killed","ENTITY"),
        "ENTITY_KILLED_BY"=>("killed_by","ENTITY"),
        _=>("custom","UNTYPED"),
    }
}

fn stat_entry(name:&str)->String{
    let key=match name{
        "PLAY_ONE_MINUTE"=>"PLAY_TIME",
        "DROP_COUNT"=>"DROP",
        "ARMOR_CLEANED"=>"CLEAN_ARMOR",
        "BANNER_CLEANED"=>"CLEAN_BANNER",
        "CAKE_SLICES_EATEN"=>"EAT_CAKE_SLICE",
        "CAULDRON_FILLED"=>"FILL_CAULDRON",
        "CAULDRON_USED"=>"USE_CAULDRON",
        "ITEM_ENCHANTED"=>"ENCHANT_ITEM",
        "FLOWER_POTTED"=>"POT_FLOWER",
        "NOTEBLOCK_PLAYED"=>"PLAY_NOTEBLOCK",
        "NOTEBLOCK_TUNED"=>"TUNE_NOTEBLOCK",
        "RECORD_PLAYED"=>"PLAY_RECORD",
        "TRAPPED_CHEST_TRIGGERED"=>"TRIGGER_TRAPPED_CHEST",
        value if value.ends_with("_OPENED")=>return material_id(&format!("OPEN_{}",value.trim_end_matches("_OPENED"))),
        value if value.ends_with("_INSPECTED")=>return material_id(&format!("INSPECT_{}",value.trim_end_matches("_INSPECTED"))),
        value if value.ends_with("_INTERACTION")=>return material_id(&format!("INTERACT_WITH_{}",value.trim_end_matches("_INTERACTION"))),
        name=>name,
    };
    material_id(key)
}

fn invalid(message:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",message)}

impl Execution<'_>{
    fn player_statistic(&mut self,id:u128,method:&str,args:&[Value])->Result<Value>{
        let name=self.text(arg(args,0)?)?;
        let (group,kind)=stat_type(name);
        let group=format!("minecraft:{group}");
        let (entry,n)=if kind=="UNTYPED"{(stat_entry(name),1)}
            else{(material_id(self.text(arg(args,1)?)?),2)};
        self.charge(128)?;
        let read=||invalid("invalid statistic or player");
        let current=self.server_mut()?.statistic(id,&group,&entry,None).ok_or_else(read)?;
        if method=="getStatistic"{return Ok(Value::Int(current));}
        let amount=args.get(n).copied().unwrap_or(Value::Int(1)).int()?;
        if amount<0||amount==0&&method!="setStatistic"{return Err(invalid("invalid statistic amount"));}
        let next=match method{
            "incrementStatistic"=>current.checked_add(amount),
            "decrementStatistic"=>current.checked_sub(amount),
            _=>Some(amount),
        }.filter(|value|*value>=0).ok_or_else(||invalid("statistic out of bounds"))?;
        self.server_mut()?.statistic(id,&group,&entry,Some(next)).ok_or_else(read)?;
        Ok(Value::Null)
    }

    fn saved_state(&self,player:Value)->PlayerState{
        let obj=self.object(player).ok();
        let get=|name|obj.and_then(|o|o.get(name));
        let f=|name,default|get(name).and_then(|v|v.float().ok()).unwrap_or(default);
        let i=|name,default|get(name).and_then(|v|v.int().ok()).unwrap_or(default);
        let b=|name,default|get(name).map_or(default,Value::truth);
        PlayerState{
            options:Default::default(),
            health_scale:get("sessionHealthScale").and_then(|v|v.double().ok()).unwrap_or(20.0),
            health_scaled:b("sessionHealthScaled",false),
            max_air:i("sessionMaxAir",300),
            fall_distance:f("sessionFallDistance",0.0),
            sleeping:b("sessionSleeping",false),
            sleeping_ignored:b("sessionSleepingIgnored",false),
            compass:None,
            time:PlayerTime{
                offset:get("sessionTimeOffset").and_then(|v|v.long().ok()).unwrap_or(0),
                relative:b("sessionTimeRelative",true),
            },
            rain:get("sessionRain").filter(|&v|v!=Value::Null).map(Value::truth),
            food:i("sessionFood",20),
            saturation:f("sessionSaturation",5.0),
            exhaustion:f("sessionExhaustion",0.0),
            air:i("sessionAir",300),
            fire:i("sessionFireTicks",0),
            frozen:i("sessionFreezeTicks",0),
            portal_cooldown:i("sessionPortalCooldown",0),
            invulnerable_time:i("sessionNoDamageTicks",0),
            age:i("sessionAge",0).max(0) as u32,
            exp:f("sessionExp",0.0),
            level:i("sessionLevel",0),
            total:i("sessionTotalExp",0),
            flying:b("sessionFlying",false),
            on_ground:b("sessionOnGround",true),
            gliding:b("sessionGliding",false),
            swimming:b("sessionSwimming",false),
            in_water:false,
            in_lava:false,
            may_fly:b("sessionAllowFlight",false),
            walk_speed:f("sessionWalkSpeed",0.2),
            fly_speed:f("sessionFlySpeed",0.1),
            invulnerable:b("sessionInvulnerable",false),
            sprinting:b("sessionSprinting",false),
            sneaking:b("sessionSneaking",false),
        }
    }

    pub(super) fn store_saved_state(&mut self,player:Value,state:&PlayerState)->Result<()>{
        for (field,val) in [
            ("sessionWalkSpeed",Value::Float(state.walk_speed)),
            ("sessionFlySpeed",Value::Float(state.fly_speed)),
            ("sessionAllowFlight",state.may_fly.into()),
            ("sessionFlying",state.flying.into()),
            ("sessionFood",Value::Int(state.food)),
            ("sessionSaturation",Value::Float(state.saturation)),
            ("sessionExhaustion",Value::Float(state.exhaustion)),
            ("sessionExp",Value::Float(state.exp)),
            ("sessionLevel",Value::Int(state.level)),
            ("sessionTotalExp",Value::Int(state.total)),
            ("sessionFallDistance",Value::Float(state.fall_distance)),
            ("sessionFireTicks",Value::Int(state.fire)),
            ("sessionAir",Value::Int(state.air)),
            ("sessionMaxAir",Value::Int(state.max_air)),
            ("sessionFreezeTicks",Value::Int(state.frozen)),
            ("sessionNoDamageTicks",Value::Int(state.invulnerable_time)),
            ("sessionAge",Value::Int(state.age as i32)),
            ("sessionHealthScale",Value::Double(state.health_scale)),
            ("sessionHealthScaled",state.health_scaled.into()),
            ("sessionInvulnerable",state.invulnerable.into()),
            ("sessionSprinting",state.sprinting.into()),
            ("sessionSneaking",state.sneaking.into()),
            ("sessionSwimming",state.swimming.into()),
            ("sessionGliding",state.gliding.into()),
            ("sessionOnGround",state.on_ground.into()),
            ("sessionSleeping",state.sleeping.into()),
            ("sessionSleepingIgnored",state.sleeping_ignored.into()),
            ("sessionPortalCooldown",Value::Int(state.portal_cooldown)),
            ("sessionTimeOffset",Value::Long(state.time.offset)),
            ("sessionTimeRelative",state.time.relative.into()),
        ]{self.put(player,field,val)?;}
        if let Some(rain)=state.rain{self.put(player,"sessionRain",rain.into())?;}
        if let Some(compass)=state.compass{
            let loc=self.location_object(compass,None)?;
            self.put(player,"sessionCompass",loc)?;
        }
        Ok(())
    }

    fn store_offline_update(&mut self,player:Value,update:PlayerUpdate)->Result<()>{
        let (field,value):(&str,Value)=match update{
            PlayerUpdate::IgnoreSleep(v)=>("sessionSleepingIgnored",v.into()),
            PlayerUpdate::FallDistance(v)=>("sessionFallDistance",Value::Float(v)),
            PlayerUpdate::Food(v)=>("sessionFood",Value::Int(v)),
            PlayerUpdate::Saturation(v)=>("sessionSaturation",Value::Float(v)),
            PlayerUpdate::Exhaustion(v)=>("sessionExhaustion",Value::Float(v)),
            PlayerUpdate::Air(v)=>("sessionAir",Value::Int(v)),
            PlayerUpdate::MaxAir(v)=>("sessionMaxAir",Value::Int(v)),
            PlayerUpdate::Fire(v)=>("sessionFireTicks",Value::Int(v)),
            PlayerUpdate::Frozen(v)=>("sessionFreezeTicks",Value::Int(v)),
            PlayerUpdate::PortalCooldown(v)=>("sessionPortalCooldown",Value::Int(v)),
            PlayerUpdate::InvulnerabilityTicks(v)=>("sessionNoDamageTicks",Value::Int(v)),
            PlayerUpdate::Age(v)=>("sessionAge",Value::Int(v as i32)),
            PlayerUpdate::Progress(v)=>("sessionExp",Value::Float(v)),
            PlayerUpdate::Level(v)=>("sessionLevel",Value::Int(v)),
            PlayerUpdate::Total(v)=>("sessionTotalExp",Value::Int(v)),
            PlayerUpdate::Flight(v)=>("sessionFlying",v.into()),
            PlayerUpdate::AllowFlight(v)=>("sessionAllowFlight",v.into()),
            PlayerUpdate::WalkingSpeed(v)=>("sessionWalkSpeed",Value::Float(v)),
            PlayerUpdate::FlyingSpeed(v)=>("sessionFlySpeed",Value::Float(v)),
            PlayerUpdate::Invulnerable(v)=>("sessionInvulnerable",v.into()),
            PlayerUpdate::Sprinting(v)=>("sessionSprinting",v.into()),
            PlayerUpdate::Swimming(v)=>("sessionSwimming",v.into()),
            PlayerUpdate::Gliding(v)=>("sessionGliding",v.into()),
            PlayerUpdate::Sneaking(v)=>("sessionSneaking",v.into()),
            PlayerUpdate::HealthScale(scale,scaled)=>{
                self.put(player,"sessionHealthScale",Value::Double(scale))?;
                ("sessionHealthScaled",scaled.into())
            }
            PlayerUpdate::Time(time)=>{
                self.put(player,"sessionTimeOffset",Value::Long(time.offset))?;
                ("sessionTimeRelative",time.relative.into())
            }
            PlayerUpdate::Weather(rain)=>("sessionRain",rain.map_or(Value::Null,Value::from)),
            PlayerUpdate::Compass(loc)=>{
                let loc=self.location_object(loc,None)?;
                ("sessionCompass",loc)
            }
            _=>return Ok(()),
        };
        self.put(player,field,value)
    }

    pub(super) fn player_state(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Float,Null};
        if m.class==STAT{
            return Ok(Some(match m.name{
                "getType"=>self.enum_value(STAT_TYPE,stat_type(self.text(this)?).1)?,
                "isSubstatistic"=>(stat_type(self.text(this)?).1!="UNTYPED").into(),
                "isBlock"=>(stat_type(self.text(this)?).1=="BLOCK").into(),
                "getKey"=>self.key(&stat_entry(self.text(this)?))?,
                _=>return Ok(None),
            }));
        }
        let Ok(class)=self.vm.heap.class(this)else{return Ok(None)};
        if !matches!(class,PLAYER|OFFLINE){return Ok(None);}
        let disconnected=class==PLAYER&&self.field(this,"disconnected").truth();
        let id=self.id(this)?;
        let first=||arg(args,0);
        let state=||if disconnected{
            Ok(self.saved_state(this))
        }else{
            self.server()?.state(id).ok_or_else(||Fault::new("java/lang/IllegalStateException","player is offline"))
        };
        let answer=match m.name{
            "kick"|"kickPlayer"=>{
                let reason=match args.first().copied(){
                    Some(value) if value!=Null=>self.message(value)?,
                    _=>crate::Message::literal("Kicked by an operator."),
                };
                let cause=if let Some(&code)=args.get(1){self.text(code)?.to_owned()}else{"PLUGIN".to_owned()};
                self.request_kick(id,&reason,&cause)?;
                Null
            }
            "getStatistic"|"incrementStatistic"|"decrementStatistic"|"setStatistic"=>self.player_statistic(id,m.name,args)?,
            "getLocale"|"locale"=>{
                let locale=if disconnected{
                    self.text(self.field(this,"sessionLocale")).unwrap_or("en_us").to_owned()
                }else{
                    self.server()?.language(id).ok_or_else(||invalid("player is offline"))?.to_owned()
                };
                let tag=self.string(locale)?;
                if m.name=="getLocale"{tag}else{
                    self.invoke(Member::new("java/util/Locale","forLanguageTag","(Ljava/lang/String;)Ljava/util/Locale;"),None,&[tag],true)?
                }
            }
            "getPlayerWeather"=>match state()?.rain {
                Some(rain)=>self.enum_value("org/bukkit/WeatherType",if rain{"DOWNFALL"}else{"CLEAR"})?,
                None=>Null,
            },
            "getBedSpawnLocation"|"getRespawnLocation"|"getPotentialBedLocation"=>{
                let validate=m.name!="getPotentialBedLocation" && args.first().is_none_or(|value|value.truth());
                if let Some(loc)=self.server_mut()?.player_spawn(id,validate){
                    self.location_object(loc,None)?
                }else{Null}
            }
            "isSleeping"=>state()?.sleeping.into(),
            "isSleepingIgnored"=>state()?.sleeping_ignored.into(),
            "getCompassTarget"=>{
                let target=if disconnected{
                    let compass=self.field(this,"sessionCompass");
                    if compass!=Null{self.location(compass)?}else{self.entity_location(this)?}
                }else if let Some(target)=state()?.compass{target}
                else{
                    let level=self.server()?.location(id).ok_or_else(||invalid("player is offline"))?.world;
                    self.server()?.world(level).ok_or_else(||invalid("missing world"))?.spawn
                };
                self.location_object(target,None)?
            }
            "getPlayerTimeOffset"=>Value::Long(state()?.time.offset),
            "isPlayerTimeRelative"=>state()?.time.relative.into(),
            "getPlayerTime"=>{
                let server=self.server()?;
                let world_time=if disconnected{
                    server.world(0).map_or(0,|w|w.time)
                }else{
                    server.location(id).and_then(|location|server.world(location.world)).ok_or_else(||invalid("unknown world"))?.time
                };
                Value::Long(state()?.time.resolve(world_time))
            }
            "getAddress"=>{
                if !self.field(this,"disconnected").truth()&&let Some(address)=self.server()?.client_address(id){self.socket_address(address)?}else{self.field(this,"sessionAddress")}
            }
            "getHealthScale"=>Value::Double(state()?.health_scale),
            "isHealthScaled"=>state()?.health_scaled.into(),
            "getFoodLevel"=>Int(state()?.food),
            "getSaturation"=>Float(state()?.saturation),
            "getExhaustion"=>Float(state()?.exhaustion),
            "getMaximumAir"=>Int(state()?.max_air),
            "getFallDistance"=>Float(state()?.fall_distance),
            "getRemainingAir"=>Int(state()?.air),
            "getFireTicks"=>Int(state()?.fire),
            "getPortalCooldown"=>Int(state()?.portal_cooldown),
            "getFreezeTicks"=>Int(state()?.frozen),
            "getNoDamageTicks"=>Int(state()?.invulnerable_time),
            "getTicksLived"=>Int(state()?.age as i32),
            "getExp"=>Float(state()?.exp),
            "getLevel"=>Int(state()?.level),
            "getTotalExperience"=>Int(state()?.total),
            "isFlying"=>state()?.flying.into(),
            "isOnGround"=>state()?.on_ground.into(),
            "isGliding"=>state()?.gliding.into(),
            "isSwimming"=>state()?.swimming.into(),
            "isInWater"=>state()?.in_water.into(),
            "isInLava"=>state()?.in_lava.into(),
            "getAllowFlight"=>state()?.may_fly.into(),
            "getWalkSpeed"=>Float(state()?.walk_speed),
            "getFlySpeed"=>Float(state()?.fly_speed),
            "isInvulnerable"=>state()?.invulnerable.into(),
            "isSprinting"=>state()?.sprinting.into(),
            "isSneaking"=>state()?.sneaking.into(),
            _=>{
                let update=match m.name{
                    "sendHealthUpdate" if args.is_empty()=>PlayerUpdate::ResendHealth,
                    "setSleepingIgnored"=>PlayerUpdate::IgnoreSleep(first()?.truth()),
                    "setCompassTarget"=>PlayerUpdate::Compass(self.location(first()?)?),
                    "setBedSpawnLocation"|"setRespawnLocation"=>{
                        let loc=first()?;
                        PlayerUpdate::Spawn(if loc==Null{None}else{Some(self.location(loc)?)},args.get(1).is_some_and(|v|v.truth()))
                    }
                    "setPlayerWeather"=>PlayerUpdate::Weather(Some(self.text(first()?)?=="DOWNFALL")),
                    "resetPlayerWeather"=>PlayerUpdate::Weather(None),
                    "setPlayerTime"=>PlayerUpdate::Time(crate::PlayerTime{offset:first()?.long()?,relative:arg(args,1)?.truth()}),
                    "resetPlayerTime"=>PlayerUpdate::Time(crate::PlayerTime::default()),
                    "setHealthScale"=>{
                        let scale=first()?.double()?;
                        if !(scale>0.0&&scale<=f64::from(f32::MAX)){return Err(invalid("health scale must be positive and finite"));}
                        PlayerUpdate::HealthScale(scale,true)
                    }
                    "setHealthScaled"=>PlayerUpdate::HealthScale(state()?.health_scale,first()?.truth()),
                    "setFoodLevel"=>PlayerUpdate::Food(first()?.int()?),
                    "setSaturation"=>PlayerUpdate::Saturation(first()?.float()?),
                    "setExhaustion"=>PlayerUpdate::Exhaustion(first()?.float()?),
                    "setFallDistance"=>PlayerUpdate::FallDistance(first()?.float()?),
                    "setMaximumAir"=>PlayerUpdate::MaxAir(first()?.int()?),
                    "setRemainingAir"=>PlayerUpdate::Air(first()?.int()?),
                    "setFireTicks"=>PlayerUpdate::Fire(first()?.int()?),
                    "setPortalCooldown"=>PlayerUpdate::PortalCooldown(first()?.int()?),
                    "setFreezeTicks"=>PlayerUpdate::Frozen(first()?.int()?),
                    "setNoDamageTicks"=>PlayerUpdate::InvulnerabilityTicks(first()?.int()?),
                    "setTicksLived"=>PlayerUpdate::Age(u32::try_from(first()?.int()?).map_err(|_|invalid("invalid age"))?),
                    "setExp"=>PlayerUpdate::Progress(first()?.float()?),
                    "setLevel"=>PlayerUpdate::Level(first()?.int()?),
                    "setTotalExperience"=>PlayerUpdate::Total(first()?.int()?),
                    "giveExp"=>PlayerUpdate::GivePoints(first()?.int()?),
                    "giveExpLevels"=>PlayerUpdate::GiveLevels(first()?.int()?),
                    "setFlying"=>PlayerUpdate::Flight(first()?.truth()),
                    "setAllowFlight"=>PlayerUpdate::AllowFlight(first()?.truth()),
                    "setWalkSpeed"=>PlayerUpdate::WalkingSpeed(first()?.float()?),
                    "setFlySpeed"=>PlayerUpdate::FlyingSpeed(first()?.float()?),
                    "setInvulnerable"=>PlayerUpdate::Invulnerable(first()?.truth()),
                    "setSprinting"=>PlayerUpdate::Sprinting(first()?.truth()),
                    "setGliding"=>PlayerUpdate::Gliding(first()?.truth()),
                    "setSwimming"=>{
                        let swimming=first()?.truth();
                        if self.vm.listens(super::events::SWIM)&&state()?.swimming!=swimming{
                            let event=self.new_object(super::events::SWIM)?;
                            if self.cancel_toggle(event,id,swimming)?{return Ok(Some(Null));}
                        }
                        PlayerUpdate::Swimming(swimming)
                    }
                    "setSneaking"=>PlayerUpdate::Sneaking(first()?.truth()),
                    _=>return Ok(None),
                };
                if disconnected{
                    self.store_offline_update(this,update)?;
                }else if !self.server_mut()?.update_player(id,update){
                    return Err(invalid("invalid player state change"));
                }
                Null
            }
        };
        Ok(Some(answer))
    }
}
