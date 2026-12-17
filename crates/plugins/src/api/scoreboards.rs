mod objectives;
mod teams;

use super::{PLAYER,profiles::OFFLINE};
use crate::{Message,Plugins};
use crate::java::arg;
use crate::scoreboard::{Board,Change};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const MANAGER:&str="org/bukkit/scoreboard/ScoreboardManager";
const BOARD:&str="org/bukkit/scoreboard/Scoreboard";
const TEAM:&str="org/bukkit/scoreboard/Team";
const OBJECTIVE:&str="org/bukkit/scoreboard/Objective";
const SCORE:&str="org/bukkit/scoreboard/Score";
pub(super) const CRITERIA:&str="org/bukkit/scoreboard/Criteria";
pub(super) const SLOT:&str="org/bukkit/scoreboard/DisplaySlot";
pub(super) const RENDER:&str="org/bukkit/scoreboard/RenderType";
pub(super) const OPTION:&str="org/bukkit/scoreboard/Team$Option";
pub(super) const STATUS:&str="org/bukkit/scoreboard/Team$OptionStatus";
pub(super) const VISIBILITY:&str="org/bukkit/scoreboard/NameTagVisibility";
pub(super) const SLOTS:&[&str]=&[
    "PLAYER_LIST","SIDEBAR","BELOW_NAME",
    "SIDEBAR_TEAM_BLACK","SIDEBAR_TEAM_DARK_BLUE","SIDEBAR_TEAM_DARK_GREEN","SIDEBAR_TEAM_DARK_AQUA",
    "SIDEBAR_TEAM_DARK_RED","SIDEBAR_TEAM_DARK_PURPLE","SIDEBAR_TEAM_GOLD","SIDEBAR_TEAM_GRAY",
    "SIDEBAR_TEAM_DARK_GRAY","SIDEBAR_TEAM_BLUE","SIDEBAR_TEAM_GREEN","SIDEBAR_TEAM_AQUA",
    "SIDEBAR_TEAM_RED","SIDEBAR_TEAM_LIGHT_PURPLE","SIDEBAR_TEAM_YELLOW","SIDEBAR_TEAM_WHITE",
];

pub(super) fn native(name:&str)->bool{matches!(name,MANAGER|BOARD|TEAM|OBJECTIVE|SCORE|CRITERIA)}

fn invalid(why:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",why)}
fn removed()->Fault{Fault::new("java/lang/IllegalStateException","scoreboard entry is no longer registered")}

impl Plugins {
    pub fn board_alive(&self,id:usize)->bool{
        id==0||self.heap.class(Value::Ref(id-1)).ok()==Some(BOARD)
    }
}

impl Execution<'_> {
    fn main_board(&mut self)->Result<Value>{self.named(BOARD,"main")}

    fn board_id(&self,board:Value)->Result<usize>{
        if self.vm.heap.class(board)?!=BOARD{return Err(invalid("expected a scoreboard"));}
        Ok(if self.field(board,"custom").truth(){board.index()?+1}else{0})
    }

    fn board(&self,board:Value)->Result<&dyn Board>{
        self.server()?.board(self.board_id(board)?).ok_or_else(removed)
    }

    fn change_board(&mut self,board:Value,change:Change<'_>)->Result<()>{
        let id=self.board_id(board)?;
        self.charge(48)?;
        if self.server_mut()?.change_board(id,change){Ok(())}else{Err(invalid("scoreboard rejected change"))}
    }

    fn entry_name(&mut self,value:Value)->Result<String>{
        if let Ok(text)=self.text(value){return Ok(text.to_owned());}
        let id=self.id(value)?;
        if matches!(self.vm.heap.class(value)?,PLAYER|OFFLINE){
            if let Some(name)=self.server_mut()?.profile_name(id){return Ok(name);}
            if let Ok(name)=self.text(self.field(value,"profileName")){return Ok(name.to_owned());}
        }
        Ok(calcite_java_core::uuid::uuid_to_string(id))
    }

    fn entry_player(&mut self,name:&str)->Result<Value>{
        match self.server_mut()?.profile_id(name,false){
            Some(id)=>self.offline_profile(id,Some(name.to_owned())),
            None=>Ok(Value::Null),
        }
    }

    fn board_entries(&mut self,names:Vec<String>,players:bool)->Result<Value>{
        let mut entries=Vec::with_capacity(names.len());
        for name in names{
            let item=if players{self.entry_player(&name)?}else{self.string(name)?};
            if item!=Value::Null{entries.push(item);}
        }
        self.set(entries)
    }

    fn board_member(&mut self,board:Value,class:&str,name:&str)->Result<Value>{
        let value=self.allocate(class,Data::Text(name.to_owned()))?;
        self.put(value,"board",board)?;
        Ok(value)
    }

    fn display_text(&mut self,display:Message,m:Member<'_>)->Result<Value>{
        if m.result()=="Ljava/lang/String;"{self.string(display.serialize_legacy('§',true,true))}else{self.component(display)}
    }

    fn slot_index(&self,value:Value)->Result<usize>{
        let index=self.field(value,"ordinal").int()? as usize;
        if self.vm.heap.class(value)?!=SLOT||index>=SLOTS.len(){return Err(invalid("invalid scoreboard slot"));}
        Ok(index)
    }

    pub(super) fn scoreboard_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (_,"getScoreboardManager")=>self.named(MANAGER,"server")?,
            (MANAGER,"getMainScoreboard")=>self.main_board()?,
            (MANAGER,"getNewScoreboard")=>{
                let board=self.new_object(BOARD)?;
                self.put(board,"custom",true.into())?;
                self.change_board(board,Change::Create)?;
                board
            }
            (CRITERIA,_)=>return self.criteria_method(m,this,args),
            (TEAM|OBJECTIVE|SCORE,"getScoreboard")=>self.field(this,"board"),
            (TEAM|OBJECTIVE,"getName")=>self.string(self.text(this)?.to_owned())?,
            (TEAM|OBJECTIVE,"unregister")=>{
                let board=self.field(this,"board");
                let name=self.text(this)?.to_owned();
                let action=if m.class==TEAM{Change::RemoveTeam(&name)}else{Change::RemoveObjective(&name)};
                if board==Null{return Err(removed());}
                self.change_board(board,action)?;
                self.put(this,"board",Null)?;
                Null
            }
            (TEAM,_)=>return self.board_team(m,this,args),
            (OBJECTIVE,_)=>return self.board_objective(m,this,args),
            (SCORE,_)=>return self.board_score(m,this,args),
            (BOARD,"registerNewTeam"|"getTeam")=>{
                let name=self.text(first()?)?.to_owned();
                if m.name=="registerNewTeam"{
                    if name.is_empty()||name.encode_utf16().count()>32767{return Err(invalid("invalid team name"));}
                    self.change_board(this,Change::AddTeam(&name))?;
                }else if self.board(this)?.team_settings(&name).is_none(){return Ok(Some(Null));}
                self.board_member(this,TEAM,&name)?
            }
            (BOARD,"getEntryTeam"|"getPlayerTeam"|"getEntityTeam")=>{
                let entry=self.entry_name(first()?)?;
                match self.board(this)?.entry_team(&entry){
                    Some(name)=>self.board_member(this,TEAM,&name)?,
                    None=>Null,
                }
            }
            (BOARD,"getTeams"|"getObjectives"|"getObjectivesByCriteria")=>{
                let board=self.board(this)?;
                let (class,mut names)=if m.name=="getTeams"{(TEAM,board.team_names())}else{(OBJECTIVE,board.objectives_list())};
                if let Some(&rule)=args.first(){
                    let criteria=self.text(rule)?;
                    names.retain(|name|board.objective_settings(name).is_some_and(|info|info.criteria==criteria));
                }
                let values=names.iter().map(|name|self.board_member(this,class,name)).collect::<Result<_>>()?;
                self.set(values)?
            }
            (BOARD,"registerNewObjective")=>{
                let name=self.text(first()?)?.to_owned();
                if name.is_empty()||name.encode_utf16().count()>32767{return Err(invalid("invalid objective name"));}
                let criteria=self.text(arg(args,1)?)?.to_owned();
                let display=args.get(2).copied().filter(|&v|v!=Null).map(|v|self.message(v)).transpose()?;
                let hearts=args.get(3).map(|&render|self.text(render).map(|style|style=="HEARTS")).transpose()?;
                self.change_board(this,Change::AddObjective(&name,&criteria,display.as_ref(),hearts))?;
                self.board_member(this,OBJECTIVE,&name)?
            }
            (BOARD,"getObjective")=>{
                let input=first()?;
                let name=if self.vm.heap.class(input)?==SLOT{
                    self.board(this)?.display_slot(self.slot_index(input)?)
                }else{
                    let name=self.text(input)?;
                    self.board(this)?.objective_settings(name).map(|_|name.to_owned())
                };
                match name{
                    Some(name)=>self.board_member(this,OBJECTIVE,&name)?,
                    None=>Null,
                }
            }
            (BOARD,"getPlayers"|"getEntries")=>self.board_entries(self.board(this)?.entries(),m.name=="getPlayers")?,
            (BOARD,"getScores"|"getScoresFor")=>{
                let entry=self.entry_name(first()?)?;
                let mut entries=Vec::new();
                for name in self.board(this)?.objectives_list(){
                    let objective=self.board_member(this,OBJECTIVE,&name)?;
                    entries.push(self.score_value(objective,&entry)?);
                }
                self.set(entries)?
            }
            (BOARD,"resetScores"|"resetScoresFor")=>{
                let name=self.entry_name(first()?)?;
                self.change_board(this,Change::Reset(&name,None))?;
                Null
            }
            (BOARD,"clearSlot")=>{self.change_board(this,Change::Clear(self.slot_index(first()?)?))?;Null}
            (_,"getScoreboardEntryName")=>{
                let name=self.entry_name(this)?;
                self.string(name)?
            }
            (_,"getScoreboard")=>{
                let board=self.field(this,"scoreboard");
                if board==Null{self.main_board()?}else{board}
            }
            (_,"setScoreboard")=>{
                let board=first()?;
                self.change_board(board,Change::Show(self.id(this)?))?;
                self.put(this,"scoreboard",board)?;
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
