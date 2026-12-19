use crate::{Sender,java::arg,vm::{Data,Execution,Fault,Member,Result,Value}};
use super::SYNTAX;

pub(crate) const ENTITY:&str="net/minecraft/commands/arguments/EntityArgument";
const GAME_PROFILE:&str="net/minecraft/commands/arguments/GameProfileArgument";
const SELECTOR:&str="net/minecraft/commands/arguments/selector/EntitySelector";
pub(super) const FACTORY:&str="io/papermc/paper/command/brigadier/argument/ArgumentTypes";
pub(super) const RESOLVER:&str="io/papermc/paper/command/brigadier/argument/resolvers/ArgumentResolver";
const BASE:&str="io/papermc/paper/command/brigadier/argument/resolvers/selector/SelectorArgumentResolver";
const PROFILES:&str="io/papermc/paper/command/brigadier/argument/resolvers/PlayerProfileListResolver";
const PLAYERS:&str="io/papermc/paper/command/brigadier/argument/resolvers/selector/PlayerSelectorArgumentResolver";
const ENTITIES:&str="io/papermc/paper/command/brigadier/argument/resolvers/selector/EntitySelectorArgumentResolver";

pub(super) fn native(class:&str)->bool{matches!(class,ENTITY|GAME_PROFILE|SELECTOR|FACTORY|RESOLVER|BASE|PLAYERS|PROFILES|ENTITIES)}
pub(super) fn assignable(class:&str,target:&str)->bool{
    match target{
        "com/mojang/brigadier/arguments/ArgumentType"=>matches!(class,ENTITY|GAME_PROFILE),
        RESOLVER=>matches!(class,BASE|PLAYERS|PROFILES|ENTITIES),
        BASE=>matches!(class,PLAYERS|ENTITIES),
        _=>false
    }
}

impl Execution<'_>{
    fn parse_selector(&mut self,this:Value,reader:Value)->Result<Value>{
        let input=self.command_remaining(reader)?;
        let single=self.field(this,"single").truth();
        let players=self.field(this,"playersOnly").truth();
        let result=self.server()?.select(input,single,players,None).map_err(|e|Fault::new(SYNTAX,e))?;
        let text=self.advance_command_reader(reader,result.consumed)?;
        let class=if self.field(this,"profiles").truth(){PROFILES}else if self.field(this,"resolver").truth(){if players{PLAYERS}else{ENTITIES}}else{SELECTOR};
        let value=self.allocate(class,Data::Text(text))?;
        self.put(value,"playersOnly",players.into())?;
        self.put(value,"single",single.into())?;
        self.put(value,"maxResults",Value::Int(result.limit))?;
        self.put(value,"includesEntities",result.includes_entities.into())?;
        self.put(value,"currentEntity",result.current_entity.into())?;
        Ok(value)
    }

    pub(in crate::api) fn select_entities(&mut self,sender:Sender,selector:Value,single:bool,players:bool,required:bool)->Result<Value>{
        let selection=self.server()?.select(self.text(selector)?,single,players,Some(sender))
            .map_err(|e|Fault::new(if required{SYNTAX}else{"java/lang/IllegalArgumentException"},e))?;
        if required&&selection.targets.is_empty(){
            return Err(Fault::new(SYNTAX,if players{"argument.entity.notfound.player"}else{"argument.entity.notfound.entity"}));
        }
        self.charge(selection.targets.len()*8)?;
        let mut values=Vec::with_capacity(selection.targets.len());
        for id in selection.targets{
            let value=self.entity_value(id)?;
            if value!=Value::Null{values.push(value);}
        }
        self.list(values)
    }

    pub(super) fn selector_argument(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match (m.class,m.name){
            (ENTITY,"<init>")=>{
                self.put(this,"single",arg(args,0)?)?;
                self.put(this,"playersOnly",arg(args,1)?)?;
                Value::Null
            }
            (ENTITY|FACTORY,"entity"|"entities"|"player"|"players"|"playerProfiles")=>{
                let value=self.new_object(ENTITY)?;
                self.put(value,"single",matches!(m.name,"player"|"entity").into())?;
                self.put(value,"playersOnly",m.name.starts_with("player").into())?;
                self.put(value,"profiles",(m.name=="playerProfiles").into())?;
                self.put(value,"resolver",(m.class==FACTORY).into())?;
                value
            }
            (GAME_PROFILE,"gameProfile")=>{
                let value=self.new_object(GAME_PROFILE)?;
                self.put(value,"playersOnly",true.into())?;
                value
            }
            (_,"parse") if matches!(self.vm.heap.class(this).ok(),Some(ENTITY|GAME_PROFILE))=>self.parse_selector(this,arg(args,0)?)?,
            (GAME_PROFILE,"getGameProfiles")=>{
                let context=arg(args,0)?;
                let selector=self.command_argument(context,arg(args,1)?)?;
                let from=self.as_sender(self.field(self.field(context,"source"),"sender")).ok_or_else(Fault::null)?;
                let players=self.select_entities(from,selector,false,true,true)?;
                let mut identities=Vec::new();
                for player in self.vm.heap.values(players)?.to_vec(){
                    let id=self.virtual_call(player,"getUniqueId","()Ljava/util/UUID;",&[])?;
                    let name=self.virtual_call(player,"getName","()Ljava/lang/String;",&[])?;
                    identities.push(self.name_and_id(id,name)?);
                }
                self.list(identities)?
            }
            (_,"resolve") if self.vm.heap.class(this).ok()==Some(PROFILES)=>{
                let from=self.as_sender(self.field(arg(args,0)?,"sender")).ok_or_else(Fault::null)?;
                let players=self.select_entities(from,this,false,true,true)?;
                let mut profiles=Vec::new();
                for player in self.vm.heap.values(players)?.to_vec(){
                    profiles.push(self.virtual_call(player,"getPlayerProfile","()Lcom/destroystokyo/paper/profile/PlayerProfile;",&[])?);
                }
                self.list(profiles)?
            }
            (_,"resolve") if matches!(self.vm.heap.class(this).ok(),Some(PLAYERS|ENTITIES))=>{
                let from=self.as_sender(self.field(arg(args,0)?,"sender")).ok_or_else(Fault::null)?;
                self.select_entities(from,this,self.field(this,"single").truth(),self.field(this,"playersOnly").truth(),true)?
            }
            (SELECTOR, "findPlayers" | "findEntities" | "findSingleEntity" | "findSinglePlayer") |
            (ENTITY, "getPlayers" | "getEntities" | "getEntity" | "getPlayer") => {
                let context = arg(args, 0)?;
                let (source, selector) = if m.class == ENTITY {
                    (self.field(context, "source"), self.command_argument(context, arg(args, 1)?)?)
                } else {
                    (context, this)
                };
                let from = self.as_sender(self.field(source, "sender")).ok_or_else(Fault::null)?;
                let single = m.name.ends_with("Entity") || m.name.ends_with("Player");
                let players = m.name.ends_with("Players") || m.name.ends_with("Player");
                let entities = self.select_entities(from, selector, single, players, single || m.class == ENTITY)?;
                let mut handles=Vec::new();
                for bukkit in self.vm.heap.values(entities)?.to_vec(){
                    handles.push(self.entity_handle(bukkit)?);
                }
                if single{*handles.first().ok_or_else(Fault::null)?}else{self.list(handles)?}
            }
            (SELECTOR,"getMaxResults")=>self.field(this,"maxResults"),
            (SELECTOR,"includesEntities")=>self.field(this,"includesEntities"),
            (SELECTOR,"isSelfSelector")=>self.field(this,"currentEntity"),
            (SELECTOR,"usesSelector")=>self.text(this)?.starts_with('@').into(),
            (ENTITY,"getExamples")=>{
                let examples=["Alex","@p","@e[type=minecraft:chicken]"].into_iter().map(|s|self.string(s)).collect::<Result<_>>()?;
                self.list(examples)?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
