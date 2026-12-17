use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{EntityPacket,Message};

const BOARD:&str="net/minecraft/world/scores/Scoreboard";
const TEAM:&str="net/minecraft/world/scores/Team";
const PLAYER_TEAM:&str="net/minecraft/world/scores/PlayerTeam";
const VISIBILITY:&str="net/minecraft/world/scores/Team$Visibility";
const COLLISION:&str="net/minecraft/world/scores/Team$CollisionRule";
pub(super) const COLOR:&str="net/minecraft/world/scores/TeamColor";
pub(super) const PACKET:&str="ClientboundSetPlayerTeamPacket";

pub(super) fn native(name:&str)->bool{
    matches!(name,BOARD|TEAM|PLAYER_TEAM|COLOR)
}

impl Execution<'_> {
    fn init_team(&mut self,team:Value,board:Value,name:Value)->Result<()>{
        let display=Message::literal(self.packet_text(name)?);
        let display=self.allocate(super::data::COMPONENT,Data::Rich(Box::new(display)))?;
        let empty=self.allocate(super::data::COMPONENT,Data::Rich(Box::default()))?;
        let visibility=self.enum_value(VISIBILITY,"ALWAYS")?;
        let collision=self.enum_value(COLLISION,"ALWAYS")?;
        let color=self.boxed("java/util/Optional",Value::Null)?;
        let members=self.set(Vec::new())?;
        for (key,value) in [("Name",name),("Scoreboard",board),("DisplayName",display),("PlayerPrefix",empty),
            ("PlayerSuffix",empty),("NameTagVisibility",visibility),("DeathMessageVisibility",visibility),
            ("CollisionRule",collision),("Color",color),("Players",members),("AllowFriendlyFire",Value::Int(1)),
            ("SeeFriendlyInvisibles",Value::Int(1))] {
            self.put(team,key,value)?;
        }
        Ok(())
    }

    pub(super) fn team_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (BOARD,"<init>")=>{ self.object_mut(this)?.data=Data::Map(Vec::new()); Value::Null }
            (BOARD,"addPlayerTeam"|"getPlayerTeam")=>{
                let key=first()?;
                let team=self.pairs(this)?.iter().find(|(k,_)| self.text(*k).ok()==self.text(key).ok()).map(|(_,v)|*v);
                if m.name=="getPlayerTeam"{team.unwrap_or_default()}else{
                    if team.is_some(){return Err(Fault::invalid("duplicate team name"));}
                    let team=self.new_object(PLAYER_TEAM)?;
                    self.init_team(team,this,key)?;
                    self.map_put(this,key,team)?;
                    team
                }
            }
            (BOARD,"getPlayerTeams"|"getTeamNames")=>{
                let teams=self.pairs(this)?.iter().map(|(k,v)|if m.name=="getPlayerTeams"{*v}else{*k}).collect();
                self.list(teams)?
            }
            (BOARD,"removePlayerTeam")=>{
                let team=first()?;
                self.pairs_mut(this)?.retain(|(_,entry)|*entry!=team);
                Value::Null
            }
            (PLAYER_TEAM,"<init>")=>{
                self.init_team(this,first()?,arg(args,1)?)?;
                Value::Null
            }
            (PLAYER_TEAM|TEAM,"isAllowFriendlyFire"|"canSeeFriendlyInvisibles")=>{
                self.field(this,if m.name.starts_with("is"){"AllowFriendlyFire"}else{"SeeFriendlyInvisibles"})
            }
            (PLAYER_TEAM|TEAM,name) if name.starts_with("get") && self.object(this)?.get(&name[3..]).is_some()=>self.field(this,&name[3..]),
            (PLAYER_TEAM|TEAM,name) if name.starts_with("set") && matches!(&name[3..],
                "AllowFriendlyFire"|"SeeFriendlyInvisibles"|"PlayerPrefix"|"PlayerSuffix"|"DisplayName"|
                "Color"|"NameTagVisibility"|"DeathMessageVisibility"|"CollisionRule")=>{
                let value=if first()?==Value::Null && matches!(name,"setPlayerPrefix"|"setPlayerSuffix"){
                    self.allocate(super::data::COMPONENT,Data::Rich(Box::default()))?
                }else{first()?};
                self.put(this,&name[3..],value)?;
                Value::Null
            }
            (class,"createAddOrModifyPacket"|"createRemovePacket") if super::kind(class)==Some(PACKET)=>{
                let team=self.copy_object(first()?,PLAYER_TEAM)?;
                let members=self.iterable_items(self.field(team,"Players"))?;
                let players=self.set(members)?;
                self.put(team,"Players",players)?;
                let mut fields=vec![team];
                if m.name=="createAddOrModifyPacket"{fields.push(arg(args,1)?);}
                self.allocate(class,Data::Values(fields))?
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    pub(super) fn team_packet(&mut self,values:&[Value])->Result<EntityPacket>{
        let team=arg(values,0)?;
        let name=self.packet_text(self.field(team,"Name"))?.to_owned();
        if values.len()==1{return Ok(EntityPacket::RemoveTeam(name));}
        let players=if arg(values,1)?.truth(){
            let players=self.iterable_items(self.field(team,"Players"))?;
            if players.len()>4096{return Err(Fault::invalid("too many team entries"));}
            Some(players.into_iter().map(|player|self.packet_text(player).map(str::to_owned)).collect::<Result<_>>()?)
        }else{None};
        let options=u8::from(self.field(team,"AllowFriendlyFire").truth())|(u8::from(self.field(team,"SeeFriendlyInvisibles").truth())<<1);
        let color=self.field(self.field(team,"Color"),"value");
        let color=if color==Value::Null{None}else{
            let name=self.text(color)?;
            Some(crate::message::COLORS.iter().position(|c|c.eq_ignore_ascii_case(name))
                .ok_or_else(||Fault::invalid("unknown team color"))? as i32)
        };
        Ok(EntityPacket::Team{
            name,players,color,options,
            display:self.message(self.field(team,"DisplayName"))?,
            prefix:self.message(self.field(team,"PlayerPrefix"))?,
            suffix:self.message(self.field(team,"PlayerSuffix"))?,
            visibility:self.field(self.field(team,"NameTagVisibility"),"ordinal").int()?,
            collision:self.field(self.field(team,"CollisionRule"),"ordinal").int()?,
        })
    }
}
