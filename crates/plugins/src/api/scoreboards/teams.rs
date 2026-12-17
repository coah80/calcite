use super::{OPTION,STATUS,VISIBILITY,invalid,removed};

use crate::api::{CHAT_COLOR,adventure::NAMED_COLOR};
use crate::java::arg;
use crate::message::COLORS;
use crate::scoreboard::Change;
use crate::vm::{Execution,Member,Result,Value};

impl Execution<'_>{
    fn option_index(&self,option:Value)->Result<usize>{
        let index=self.field(option,"ordinal").int()? as usize;
        if self.vm.heap.class(option)?!=OPTION||index>2{return Err(invalid("invalid team option"));}
        Ok(index)
    }

    fn team_color(&self,value:Value)->Result<Option<usize>>{
        if value==Value::Null{return Ok(None);}
        let name=if self.vm.heap.class(value)?==CHAT_COLOR{self.text(self.field(value,"name"))?}else{self.text(value)?};
        if name=="RESET"{return Ok(None);}
        COLORS.iter().position(|&color|color.eq_ignore_ascii_case(name)).map(Some).ok_or_else(||invalid("not a team color"))
    }

    pub(super) fn board_team(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let board=self.field(this,"board");
        let team=self.text(this)?.to_owned();
        let mut settings=self.board(board)?.team_settings(&team).ok_or_else(removed)?;
        let value=match m.name{
            "getSize"=>Value::Int(self.board(board)?.team_entries(&team).len() as i32),
            "getEntries"|"getPlayers"=>self.board_entries(self.board(board)?.team_entries(&team),m.name=="getPlayers")?,
            "hasEntry"|"hasPlayer"|"hasEntity"=>{
                let entry=self.entry_name(first()?)?;
                self.board(board)?.entry_team(&entry).is_some_and(|name|name==team).into()
            }
            "addEntry"|"addPlayer"|"addEntity"|"removeEntry"|"removePlayer"|"removeEntity"|
            "addEntries"|"addEntities"|"removeEntries"|"removeEntities"=>{
                let members=if m.name.ends_with("ies"){self.iterable_items(first()?)?}else{vec![first()?]};
                let mut changed=false;
                let id=self.board_id(board)?;
                for member in members{
                    let entry=self.entry_name(member)?;
                    if entry.encode_utf16().count()>32767{return Err(invalid("team entry too long"));}
                    self.charge(48)?;
                    changed|=self.server_mut()?.change_board(id,Change::Member(&team,&entry,m.name.starts_with("add")));
                }
                if m.result()=="V"{Null}else{changed.into()}
            }
            "allowFriendlyFire"=>settings.friendly_fire.into(),
            "canSeeFriendlyInvisibles"=>settings.see_invisibles.into(),
            "getColor"=>self.enum_value(CHAT_COLOR,&settings.color.map_or_else(||"RESET".into(),|i|COLORS[i].to_ascii_uppercase()))?,
            "color" if args.is_empty()=>match settings.color{
                Some(i)=>self.named(NAMED_COLOR,COLORS[i])?,
                None=>Null,
            }
            "getDisplayName"|"displayName" if args.is_empty()=>self.display_text(settings.display,m)?,
            "getPrefix"|"prefix" if args.is_empty()=>self.display_text(settings.prefix,m)?,
            "getSuffix"|"suffix" if args.is_empty()=>self.display_text(settings.suffix,m)?,
            "getNameTagVisibility"=>self.enum_at(VISIBILITY,settings.options[0] as i32)?,
            "getOption"=>self.enum_at(STATUS,settings.options[self.option_index(first()?)?] as i32)?,
            _=>{
                match m.name{
                    "setDisplayName"|"displayName"=>settings.display=self.message(first()?)?,
                    "setPrefix"|"prefix"=>settings.prefix=if first()?==Null{Default::default()}else{self.message(first()?)?},
                    "setSuffix"|"suffix"=>settings.suffix=if first()?==Null{Default::default()}else{self.message(first()?)?},
                    "setAllowFriendlyFire"=>settings.friendly_fire=first()?.truth(),
                    "setCanSeeFriendlyInvisibles"=>settings.see_invisibles=first()?.truth(),
                    "setColor"|"color"=>settings.color=self.team_color(first()?)?,
                    "setNameTagVisibility"=>settings.options[0]=self.field(first()?,"ordinal").int()? as usize,
                    "setOption"=>settings.options[self.option_index(first()?)?]=self.field(arg(args,1)?,"ordinal").int()? as usize,
                    _=>return Ok(None),
                }
                self.change_board(board,Change::UpdateTeam(&team,&settings))?;
                Null
            }
        };
        Ok(Some(value))
    }
}
