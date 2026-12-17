use super::{INFO_ENTRY,entity::GAME_TYPE};
use crate::vm::{Execution,Fault,Result,Value};
use crate::EntityPacket;

impl Execution<'_>{
    pub(super) fn info_entries(&mut self,values:Value)->Result<Value>{
        let entries=if self.vm.heap.class(values)?==INFO_ENTRY{vec![values]}else{self.iterable_items(values)?};
        if entries.len()>4096{return Err(Fault::invalid("too many player info entries"));}
        let mut converted=Vec::with_capacity(entries.len());
        for entry in entries{
            if self.vm.heap.class(entry)?==INFO_ENTRY{
                converted.push(entry);
            }else{
                let info=self.new_object(INFO_ENTRY)?;
                self.populate_info(info,entry)?;
                converted.push(info);
            }
        }
        self.list(converted)
    }

    pub(super) fn populate_info(&mut self,info:Value,player:Value)->Result<()>{
        let profile=self.game_profile(player)?;
        let id=self.id(player)?;
        let detached=self.field(player,"networkId")!=Value::Null;
        let (mode,latency,model)=if detached{
            let options=self.field(player,"clientInformation");
            ("survival",0,self.field(options,"modelCustomisation").int().unwrap_or_default() as u8)
        }else{
            let server=self.server()?;
            (server.game_mode(id,false).unwrap_or("survival"),server.ping(id),server.state(id).map_or(0,|state|state.options.model_customisation))
        };
        let mode=self.enum_value(GAME_TYPE,&mode.to_ascii_uppercase())?;
        let uuid=self.uuid(id)?;
        for (field,value) in [("profileId",uuid),("profile",profile),("listed",true.into()),
            ("latency",Value::Int(latency)),("gameMode",mode),("displayName",self.field(player,"listName")),
            ("showHat",(model&0x40!=0).into()),("listOrder",Value::Int(self.field(player,"listOrder").int().unwrap_or_default()))]{
            self.put(info,field,value)?;
        }
        Ok(())
    }

    pub(super) fn player_info_packet(&mut self,actions_set:Value,entries:Value)->Result<EntityPacket>{
                let mut actions=0u8;
                for action in self.iterable_items(actions_set)? {
                    let index=self.field(action,"ordinal").int()?;
                    if !(0..8).contains(&index){return Err(Fault::invalid("invalid player info action"));}
                    actions|=1<<index;
                }
                let entries=self.iterable_items(entries)?;
                if entries.len()>4096 {return Err(Fault::invalid("too many player info entries"));}
                let mut profiles=Vec::new();
                for entry in entries{
                    let profile=self.field(entry,"profile");
                    let id=self.id(self.field(entry,"profileId"))?;
                    let display=self.field(entry,"displayName");
                    let name=self.text(self.field(profile,"name")).unwrap_or_default();
                    if name.encode_utf16().count()>16{return Err(Fault::invalid("invalid profile name"));}
                    profiles.push(crate::ProfileEntry{
                        uuid:id,name:name.into(),properties:self.profile_values(profile)?,
                        listed:self.field(entry,"listed").truth(),
                        mode:self.field(self.field(entry,"gameMode"),"ordinal").int().unwrap_or(0),
                        latency:self.field(entry,"latency").int()?,
                        display_name:if display==Value::Null{None}else{Some(self.message(display)?)},
                        order:self.field(entry,"listOrder").int()?,hat:self.field(entry,"showHat").truth(),
                    });
                }
                Ok(EntityPacket::PlayerInfo(actions,profiles))
    }
}
