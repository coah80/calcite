use super::{CRITERIA,RENDER,SCORE,SLOT,SLOTS,invalid,removed};

use crate::java::arg;
use crate::scoreboard::Change;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

impl Execution<'_>{
    pub(in crate::api) fn criteria_constant(&mut self,name:&str)->Result<Value>{
        let name=match name{
            "DEATH_COUNT"=>"deathCount".into(),
            "PLAYER_KILL_COUNT"=>"playerKillCount".into(),
            "TOTAL_KILL_COUNT"=>"totalKillCount".into(),
            "DUMMY"|"TRIGGER"|"HEALTH"|"FOOD"|"AIR"|"ARMOR"|"XP"|"LEVEL"=>name.to_ascii_lowercase(),
            _ if name.starts_with("TEAM_KILL_")=>format!("teamkill.{}",name[10..].to_ascii_lowercase()),
            _ if name.starts_with("KILLED_BY_TEAM_")=>format!("killedByTeam.{}",name[15..].to_ascii_lowercase()),
            _=>return Err(Fault::new("java/lang/NoSuchFieldError",name)),
        };
        self.named(CRITERIA,&name)
    }

    fn render_value(&mut self,hearts:bool)->Result<Value>{
        self.enum_value(RENDER,if hearts{"HEARTS"}else{"INTEGER"})
    }

    pub(super) fn criteria_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match m.name{
            "create"=>self.named(CRITERIA,&self.text(arg(args,0)?)?.to_owned())?,
            "getName"=>self.string(self.text(this)?.to_owned())?,
            "isReadOnly"=>matches!(self.text(this)?,"health"|"food"|"air"|"armor"|"xp"|"level").into(),
            "getDefaultRenderType"=>self.render_value(self.text(this)?=="health")?,
            _=>return Ok(None),
        }))
    }

    pub(super) fn score_value(&mut self,objective:Value,entry:&str)->Result<Value>{
        if entry.encode_utf16().count()>32767{return Err(invalid("score entry too long"));}
        let score=self.allocate(SCORE,Data::Text(entry.to_owned()))?;
        self.put(score,"board",self.field(objective,"board"))?;
        self.put(score,"objective",objective)?;
        Ok(score)
    }

    pub(super) fn board_objective(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let board=self.field(this,"board");
        let name=self.text(this)?.to_owned();
        let mut info=self.board(board)?.objective_settings(&name).ok_or_else(removed)?;
        let value=match m.name{
            "getCriteria"=>self.string(info.criteria)?,
            "getTrackedCriteria"=>self.named(CRITERIA,&info.criteria)?,
            "isModifiable"=>(!info.read_only).into(),
            "getDisplaySlot"=>{
                let board=self.board(board)?;
                match (0..SLOTS.len()).find(|&slot|board.display_slot(slot).as_deref()==Some(&name)){
                    Some(index)=>self.enum_at(SLOT,index as i32)?,
                    None=>Null,
                }
            }
            "setDisplaySlot"=>{
                let slot=if first()?==Null{None}else{Some(self.slot_index(first()?)?)};
                self.change_board(board,Change::Display(&name,slot))?;
                Null
            }
            "getScore"|"getScoreFor"=>{
                let entry=self.entry_name(first()?)?;
                self.score_value(this,&entry)?
            }
            "getDisplayName"|"displayName" if args.is_empty()=>self.display_text(info.display,m)?,
            "getRenderType"=>self.render_value(info.hearts)?,
            "willAutoUpdateDisplay"=>info.auto_update.into(),
            "setDisplayName"|"displayName"|"setRenderType"|"setAutoUpdateDisplay"=>{
                match m.name{
                    "setRenderType"=>info.hearts=self.text(first()?)?=="HEARTS",
                    "setAutoUpdateDisplay"=>info.auto_update=first()?.truth(),
                    _=>info.display=self.message(first()?)?,
                }
                self.change_board(board,Change::UpdateObjective(&name,&info))?;
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn board_score(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let objective=self.field(this,"objective");
        let board=self.field(objective,"board");
        let name=self.text(objective)?.to_owned();
        let entry=self.text(this)?.to_owned();
        let value=match m.name{
            "getEntry"=>self.string(entry)?,
            "getPlayer"=>self.entry_player(&entry)?,
            "getObjective"=>objective,
            "isScoreSet"=>self.board(board)?.points(&name,&entry).is_some().into(),
            "getScore"=>Value::Int(self.board(board)?.points(&name,&entry).unwrap_or_default()),
            "setScore"=>{
                self.change_board(board,Change::SetScore(&name,&entry,arg(args,0)?.int()?))?;
                Value::Null
            }
            "resetScore"=>{
                self.change_board(board,Change::Reset(&entry,Some(&name)))?;
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
