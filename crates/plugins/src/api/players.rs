use super::{PLAYER,profiles::OFFLINE,inventory::material_id};
use crate::PlayerUpdate;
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
        if !matches!(self.vm.heap.class(this).ok(),Some(PLAYER|OFFLINE)){return Ok(None);}
        let id=self.id(this)?;
        let first=||arg(args,0);
        let state=||self.server()?.state(id).ok_or_else(||Fault::new("java/lang/IllegalStateException","player is offline"));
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
                let locale=self.server()?.language(id).ok_or_else(||invalid("player is offline"))?.to_owned();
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
                let target=if let Some(target)=state()?.compass{target}else{
                    let level=self.server()?.location(id).ok_or_else(||invalid("player is offline"))?.world;
                    self.server()?.world(level).ok_or_else(||invalid("missing world"))?.spawn
                };
                self.location_object(target,None)?
            }
            "getPlayerTimeOffset"=>Value::Long(state()?.time.offset),
            "isPlayerTimeRelative"=>state()?.time.relative.into(),
            "getPlayerTime"=>{
                let server=self.server()?;
                let world=server.location(id).and_then(|location|server.world(location.world)).ok_or_else(||invalid("unknown world"))?;
                Value::Long(state()?.time.resolve(world.time))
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
                if !self.server_mut()?.update_player(id,update){return Err(invalid("invalid player state change"));}
                Null
            }
        };
        Ok(Some(answer))
    }
}
