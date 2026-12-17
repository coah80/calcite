use crate::{DamageOrigin,Death,Item,Message,PlayerDeath,Plugins,RespawnState,Server,Sound};
use crate::api::{effects,registry};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

use super::{DEATH,PLAYER_DEATH};

impl Plugins{
    pub fn death_event(&mut self,server:&mut dyn Server,id:u128,source:DamageOrigin,death:&mut Death){
        let ty=if death.player.is_some(){PLAYER_DEATH}else{DEATH};
        if let Some(updated)=self.event(server,ty,|exec,event|{
            exec.populate_death(event,id,source,death)?;
            exec.fire(event)?;
            Ok(Some(exec.read_death(event,death.player.is_some())?))
        }){*death=updated;}
    }
}

impl Execution<'_>{
    fn death_items(&mut self,list:Value)->Result<Vec<Item>>{
        let mut items=Vec::new();
        let mut bytes=0usize;
        for value in self.iterable_items(list)?{
            if value==Value::Null{continue;}
            let item=self.item_data(value)?;
            if item.amount<=0||item.kind=="minecraft:air"{continue;}
            bytes=bytes.saturating_add(item.encoded.len());
            if items.len()>=4096||bytes>16*1024*1024{
                return Err(Fault::new("java/lang/IllegalArgumentException","entity death drops exceed the item limit"));
            }
            items.push(item.clone());
        }
        Ok(items)
    }

    fn populate_death(&mut self,event:Value,id:u128,source:DamageOrigin,death:&Death)->Result<()>{
        let entity=self.entity_value(id)?;
        self.put(event,"entity",entity)?;
        let source=self.damage_source(source)?;
        self.put(event,"damageSource",source)?;
        let drops=death.drops.iter().map(|item|self.item_value(item.clone())).collect::<Result<_>>()?;
        let drops=self.list(drops)?;
        self.put(event,"drops",drops)?;
        self.put(event,"droppedExp",Value::Int(death.experience))?;
        self.put(event,"reviveHealth",Value::Double(f64::from(death.revive_health)))?;
        self.put(event,"maxHealth",Value::Double(f64::from(death.revive_health)))?;
        self.put(event,"playSound",death.play_sound.into())?;
        let sound=death.sound.as_ref();
        if let Some(sound)=sound{
            let entry=self.registry_entry(registry::SOUND,&sound.name)?;
            self.put(event,"deathSound",entry)?;
            let category=self.enum_at(effects::SOURCE,sound.source)?;
            self.put(event,"soundCategory",category)?;
        }
        self.put(event,"volume",Value::Float(sound.map_or(1.,|sound|sound.volume)))?;
        self.put(event,"pitch",Value::Float(sound.map_or(1.,|sound|sound.pitch)))?;
        if let Some(player)=&death.player{
            self.put(event,"player",entity)?;
            let message=if let Some(message)=&player.message{self.component(message.clone())?}else{Value::Null};
            self.put(event,"message",message)?;
            let retain=player.retain.iter().map(|item|self.item_value(item.clone())).collect::<Result<_>>()?;
            let retain=self.list(retain)?;
            self.put(event,"retain",retain)?;
            self.put(event,"showDeathMessages",player.show_message.into())?;
            self.put(event,"dropExperience",player.drop_experience.into())?;
            self.put(event,"keepInventory",player.respawn.keep_inventory.into())?;
            self.put(event,"keepLevel",player.respawn.keep_level.into())?;
            self.put(event,"newExp",Value::Int(player.respawn.new_exp))?;
            self.put(event,"newLevel",Value::Int(player.respawn.new_level))?;
            self.put(event,"newTotalExp",Value::Int(player.respawn.new_total))?;
        }
        Ok(())
    }

    fn optional_message(&mut self,value:Value)->Result<Option<Message>>{
        (value!=Value::Null).then(||self.message(value)).transpose()
    }

    fn read_death(&mut self,event:Value,player:bool)->Result<Death>{
        let player=if player{
            let message=self.optional_message(self.field(event,"message"))?;
            let screen=self.optional_message(self.field(event,"screen"))?;
            let retain=self.death_items(self.field(event,"retain"))?;
            Some(PlayerDeath{
                message,screen,retain,
                show_message:self.field(event,"showDeathMessages").truth(),
                drop_experience:self.field(event,"dropExperience").truth(),
                respawn:RespawnState{
                    keep_level:self.field(event,"keepLevel").truth(),
                    keep_inventory:self.field(event,"keepInventory").truth(),
                    new_exp:self.field(event,"newExp").int()?,
                    new_level:self.field(event,"newLevel").int()?,
                    new_total:self.field(event,"newTotalExp").int()?,
                },
            })
        }else{None};
        let sound=self.field(event,"deathSound");
        let sound=if sound==Value::Null{None}else{
            let name=self.text(self.field(sound,"registryKey"))?.to_owned();
            Some(Sound{name,source:self.field(self.field(event,"soundCategory"),"ordinal").int().unwrap_or(0),
                volume:self.field(event,"volume").float()?,pitch:self.field(event,"pitch").float()?,seed:None})
        };
        Ok(Death{
            drops:self.death_items(self.field(event,"drops"))?,
            experience:self.field(event,"droppedExp").int()?.max(0),
            revive_health:self.field(event,"reviveHealth").double()? as f32,
            cancelled:self.cancelled(event),
            sound,
            play_sound:self.field(event,"playSound").truth(),
            player,
        })
    }

    pub(super) fn death_event_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let key=match m.name{
            "getDamageSource"=>"damageSource",
            "getDroppedExp"|"setDroppedExp"=>"droppedExp",
            "getDrops"=>"drops",
            "getReviveHealth"|"setReviveHealth"=>"reviveHealth",
            "shouldPlayDeathSound"|"setShouldPlayDeathSound"=>"playSound",
            "getDeathSound"|"setDeathSound"=>"deathSound",
            "getDeathSoundCategory"|"setDeathSoundCategory"=>"soundCategory",
            "getDeathSoundPitch"|"setDeathSoundPitch"=>"pitch",
            "getDeathSoundVolume"|"setDeathSoundVolume"=>"volume",
            "getShowDeathMessages"|"setShowDeathMessages"=>"showDeathMessages",
            "getNewExp"|"setNewExp"=>"newExp",
            "getNewLevel"|"setNewLevel"=>"newLevel",
            "getNewTotalExp"|"setNewTotalExp"=>"newTotalExp",
            "shouldDropExperience"|"setShouldDropExperience"=>"dropExperience",
            "getKeepLevel"|"setKeepLevel"=>"keepLevel",
            "getKeepInventory"|"setKeepInventory"=>"keepInventory",
            "getItemsToKeep"=>"retain",
            "deathScreenMessageOverride"=>"screen",
            "deathMessage"|"getDeathMessage"|"setDeathMessage"=>"message",
            _=>return Ok(None),
        };
        let result=if args.is_empty(){
            let value=self.field(this,key);
            if m.name=="getDeathMessage"&&value!=Null{
                let message=self.message(value)?;
                self.string(message.legacy_string('§','x',true,true))?
            }else{value}
        }else{
            let mut value=arg(args,0)?;
            if m.name=="setDeathMessage"&&value!=Null{
                value=self.component(Message::legacy(self.text(value)?,'§'))?;
            }
            if m.name=="setReviveHealth"&&!(value.double()?>0.&&value.double()?<=self.field(this,"maxHealth").double()?){
                return Err(Fault::new("java/lang/IllegalArgumentException","revive health must be positive and at most max health"));
            }
            if matches!(key,"volume"|"pitch")&&!value.float()?.is_finite(){
                return Err(Fault::new("java/lang/IllegalArgumentException","invalid sound value"));
            }
            self.put(this,key,value)?;
            Null
        };
        Ok(Some(result))
    }
}
