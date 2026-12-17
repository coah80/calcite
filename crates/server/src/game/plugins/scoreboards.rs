use std::collections::HashMap;

use calcite_plugins::scoreboard::{Board,Change,Scoreboards,Team as TeamInfo,Objective as ObjectiveInfo};
use calcite_plugins::Plugins;
use calcite_protocol::play;

use super::super::component::Component;
use super::super::scoreboard::{Criteria,Holder,Key,Objective,Packets,RenderType,Scoreboard,Team,COLLISION_RULES,SLOT_COUNT,VISIBILITIES};
use super::{Game,message,rich,send};

#[derive(Default)]
pub(in crate::game) struct PlayerBoards {
    custom: HashMap<usize,Scoreboard>,
    selected: HashMap<u128,usize>,
}

impl PlayerBoards {
    pub(super) fn forget(&mut self,uuid:u128){
        self.selected.remove(&uuid);
    }

    pub(super) fn collect(&mut self,plugins:&Plugins){
        if !self.custom.is_empty(){
            self.custom.retain(|&id,_| plugins.board_alive(id));
        }
    }

    fn current(&self,uuid:u128)->usize{
        self.selected.get(&uuid).copied().unwrap_or_default()
    }
}

impl Board for Scoreboard{
    fn team_names(&self)->Vec<String>{
        self.teams().map(|t|t.name.clone()).collect()
    }

    fn team_settings(&self,name:&str)->Option<TeamInfo>{
        let team=self.team(name)?;
        Some(TeamInfo{
            display:message(&team.display_name),
            prefix:message(&team.prefix),
            suffix:message(&team.suffix),
            color:team.color,
            friendly_fire:team.friendly_fire,
            see_invisibles:team.see_invisibles,
            options:[team.name_tag_visibility as usize,team.death_message_visibility as usize,team.collision_rule as usize],
        })
    }

    fn team_entries(&self,name:&str)->Vec<String>{
        self.team(name).map(|team|team.members().into_iter().map(str::to_owned).collect()).unwrap_or_default()
    }

    fn entry_team(&self,entry:&str)->Option<String>{self.team_of(entry).map(|team|team.name.clone())}

    fn objectives_list(&self)->Vec<String>{self.objectives().map(|o|o.name.clone()).collect()}

    fn objective_settings(&self,name:&str)->Option<ObjectiveInfo>{
        let objective=self.objective(name)?;
        Some(ObjectiveInfo{
            criteria:objective.criteria.name().to_owned(),
            display:message(&objective.display_name),
            read_only:objective.criteria.is_read_only(),
            hearts:objective.render_type==RenderType::Hearts,
            auto_update:objective.display_auto_update,
        })
    }

    fn display_slot(&self,slot:usize)->Option<String>{
        if slot>=SLOT_COUNT{return None;}
        self.display_objective(slot).map(str::to_owned)
    }
    fn entries(&self)->Vec<String>{self.tracked_players().map(str::to_owned).collect()}
    fn points(&self,name:&str,entry:&str)->Option<i32>{self.score(entry,name).map(|s|s.value)}
}

fn render_type(hearts:bool)->RenderType{if hearts{RenderType::Hearts}else{RenderType::Integer}}

fn apply(board:&mut Scoreboard,change:Change<'_>,out:&mut Packets)->bool{
    match change{
        Change::AddTeam(name)=>{
            if board.team(name).is_some()||board.team_count()>=4096{return false;}
            board.add_team(Team::new(name),out);
        }
        Change::RemoveTeam(name)=>board.remove_team(name,out),
        Change::UpdateTeam(name,info)=>{
            let [Some(display),Some(prefix),Some(suffix)]=[&info.display,&info.prefix,&info.suffix].map(rich) else{return false};
            let [tag,death,collision]=info.options;
            let (Some(&(_,tag)),Some(&(_,death)),Some(&(_,collision)))=
                (VISIBILITIES.get(tag),VISIBILITIES.get(death),COLLISION_RULES.get(collision)) else{return false};
            if info.color.is_some_and(|v|v>=16)||board.team(name).is_none(){return false;}
            board.modify_team(name,|team|{
                team.display_name=display;
                team.prefix=prefix;
                team.suffix=suffix;
                team.color=info.color;
                team.friendly_fire=info.friendly_fire;
                team.see_invisibles=info.see_invisibles;
                team.name_tag_visibility=tag;
                team.death_message_visibility=death;
                team.collision_rule=collision;
            },out);
        }
        Change::Member(team,entry,add)=>{
            if board.team(team).is_none(){return false;}
            if board.team_of(entry).is_some_and(|t|t.name==team)==add{return false;}
            return if add{board.add_to_team(entry,team,out)}else{board.remove_from_team(entry,out)};
        }
        Change::AddObjective(name,rule,display,hearts)=>{
            if board.objective(name).is_some()||board.objective_count()>=4096{return false;}
            let criteria=Criteria::by_name(rule).ok().flatten().unwrap_or_else(Criteria::dummy);
            let display_name=if let Some(value)=display{
                let Some(display)=rich(value) else{return false};
                display
            }else{Component::literal(name.to_owned())};
            board.add_objective(Objective{
                name:name.to_owned(),
                serial:0,
                render_type:hearts.map(render_type).unwrap_or_else(||criteria.default_render_type()),
                criteria,
                display_name,
                display_auto_update:false,
                number_format:None,
            });
        }
        Change::UpdateObjective(name,info)=>{
            let Some(display)=rich(&info.display) else{return false};
            if board.objective(name).is_none(){return false;}
            board.modify_objective(name,|o|{
                o.display_name=display;
                o.render_type=render_type(info.hearts);
                o.display_auto_update=info.auto_update;
            },out);
        }
        Change::RemoveObjective(name)=>board.remove_objective(name,out),
        Change::Clear(slot) if slot<SLOT_COUNT=>board.set_display_objective(slot,None,out),
        Change::Display(name,target)=>{
            if board.objective(name).is_none()||target.is_some_and(|slot|slot>=SLOT_COUNT){return false;}
            for slot in 0..SLOT_COUNT{
                if target!=Some(slot)&&board.display_objective(slot)==Some(name){board.set_display_objective(slot,None,out);}
            }
            if let Some(slot)=target&&board.display_objective(slot)!=Some(name){
                board.set_display_objective(slot,Some(name.to_owned()),out);
            }
        }
        Change::SetScore(name,entry,score)=>{
            if board.objective(name).is_none(){return false;}
            let holder=Holder::named(entry);
            return board.access(&holder,name,true).set(board,score,out).is_ok();
        }
        Change::Reset(entry,Some(name))=>{
            let Some(serial)=board.objective_serial(name) else{return false};
            board.reset_single(Key::of(entry),name,serial,out);
        }
        Change::Reset(entry,None)=>board.reset_all(entry,out),
        _=>return false,
    }
    true
}

impl Game {
    fn scoreboard_by_id(&self,id:usize)->Option<&Scoreboard>{
        if id==0{Some(&self.scoreboard)}else{self.plugin_boards.custom.get(&id)}
    }

    fn show_scoreboard(&mut self,uuid:u128,id:usize)->bool{
        let Some(player)=self.player_by_uuid(uuid) else{return false};
        let current=self.plugin_boards.current(uuid);
        if current==id{return true;}
        let Some(next)=self.scoreboard_by_id(id) else{return false};
        let commands=&self.peers[&player].commands;
        if let Some(previous)=self.scoreboard_by_id(current){
            for team in previous.teams(){send(commands,play::remove_team(&team.name));}
            for objective in previous.objectives(){
                if (0..SLOT_COUNT).any(|slot|previous.display_objective(slot)==Some(&objective.name)){
                    send(commands,play::remove_objective(&objective.name));
                }
            }
        }
        for packet in next.join_packets(){send(commands,packet);}
        if id==0{self.plugin_boards.forget(uuid);}else{self.plugin_boards.selected.insert(uuid,id);}
        true
    }

    pub(in crate::game) fn board_packets(&self,id:usize,packets:Packets){
        if packets.is_empty(){return;}
        if id==0&&self.plugin_boards.selected.is_empty(){
            for packet in packets{self.broadcast(&packet);}
            return;
        }
        for (connection,player) in self.in_game(){
            if self.plugin_boards.current(player.uuid())==id{
                for packet in &packets{send(&self.peers[&connection].commands,packet.clone());}
            }
        }
    }
}

impl Scoreboards for Game{
    fn board(&self,id:usize)->Option<&dyn Board>{self.scoreboard_by_id(id).map(|board|board as &dyn Board)}

    fn change_board(&mut self,id:usize,action:Change<'_>)->bool{
        match action{
            Change::Create=>{
                if id==0||self.plugin_boards.custom.len()>=1024{return false;}
                self.plugin_boards.custom.insert(id,Scoreboard::default());
                true
            }
            Change::Show(uuid)=>self.show_scoreboard(uuid,id),
            action=>{
                let board=if id==0{&mut self.scoreboard}else if let Some(board)=self.plugin_boards.custom.get_mut(&id){
                    board
                }else{return false};
                let mut packets=Vec::new();
                let changed=apply(board,action,&mut packets);
                self.board_packets(id,packets);
                changed
            }
        }
    }
}
