use calcite_plugins::{Location,Motion,Plugins,Worlds};
use calcite_protocol::play::{self,PlayerAction,Serverbound};

use crate::messages::ConnectionId;

use super::super::{Game,play::{HOTBAR_SIZE,Relatives},send};

impl Game{
    pub(in crate::game) fn before_player_action(&mut self,id:ConnectionId,packet:&mut Serverbound)->bool{
        let Some(player)=self.player(id)else{return false};
        let uuid=player.uuid();
        match packet{
            Serverbound::PlayerInput{shift,flags} if player.shift_key_down()!=*shift=>{
                if self.with_plugins(|vm,game|vm.cancel_sneak(game,uuid,*shift)){
                    *shift=!*shift;
                    *flags^=play::SHIFT_INPUT;
                }
            }
            Serverbound::PlayerCommand(action@(PlayerAction::StartSprinting|PlayerAction::StopSprinting),_)=>{
                let sprint=matches!(action,PlayerAction::StartSprinting);
                return player.plugin_sprinting()!=sprint&&self.with_plugins(|vm,game|vm.cancel_sprint(game,uuid,sprint));
            }
            Serverbound::PlayerAbilities{flying} if player.plugin_flight_toggle(*flying)=>{
                if self.with_plugins(|vm,game|vm.cancel_flight(game,uuid,*flying)){
                    self.with_player(id,|player,commands,_|send(commands,player.plugin_abilities()));
                    return true;
                }
            }
            Serverbound::SetCarriedItem(slot) if (0..HOTBAR_SIZE).contains(slot)=>{
                let old=i32::from(player.selected_hotbar_slot());
                let new=i32::from(*slot);
                if old!=new&&self.with_plugins(|vm,game|vm.cancel_held_slot(game,uuid,old,new)){
                    self.with_player(id,|player,commands,_|send(commands,play::set_held_slot(i32::from(player.selected_hotbar_slot()))));
                    return true;
                }
            }
            Serverbound::MovePlayer(input) if self.plugins.as_deref().is_some_and(Plugins::watches_movement)
                &&player.plugin_accepts_moves()&&(input.position.is_some()||input.rotation.is_some())=>{
                let from=player.plugin_location();
                let position=if player.vehicle().is_some(){from.position}else{input.position.unwrap_or(from.position)};
                let rotation=input.rotation.unwrap_or(from.rotation);
                if !position.into_iter().all(f64::is_finite)||!rotation.into_iter().all(f32::is_finite){return false;}
                let to=Location{world:from.world,position,rotation};
                let action=self.with_plugins(|vm,game|vm.player_move(game,uuid,from,to));
                match action{
                    Motion::Allow=>{}
                    Motion::Handled=>return true,
                    Motion::Cancel(location)=>{self.reset_move(id,location);return true;}
                    Motion::Redirect(location)=>{
                        if let Some((target,flags))=self.plugin_destination(id,location,"PLUGIN",Relatives::NONE){
                            self.teleport(uuid,target,flags.bits());
                        }
                        return true;
                    }
                }
            }
            _=>{}
        }
        false
    }

    fn reset_move(&mut self,id:ConnectionId,location:Location){
        if let Some(player)=self.player(id){
            if player.level_index()!=location.world{
                let uuid=player.uuid();
                self.teleport(uuid,location,0);
            }else{
                self.with_player(id,|player,commands,shared|player.teleport_to(shared,commands,location.position,location.rotation));
                if let Some(player)=self.player(id){
                    let entity=player.entity_id();
                    let placed=player.position();
                    self.entities[location.world].move_player(entity,placed);
                }
            }
        }
    }

    pub(in crate::game) fn plugin_destination(&mut self,id:ConnectionId,to:Location,cause:&str,flags:Relatives)->Option<(Location,Relatives)>{
        if self.plugins.is_none(){return Some((to,flags));}
        let player=self.player(id)?;
        let uuid=player.uuid();
        let from=player.plugin_location();
        match self.with_plugins(|vm,game|vm.player_teleport(game,uuid,from,to,cause,flags.bits())){
            Motion::Allow=>Some((to,flags)),
            Motion::Handled=>None,
            Motion::Cancel(origin)=>{self.reset_move(id,origin);None}
            Motion::Redirect(destination)=>Some((destination,Relatives::NONE)),
        }
    }

    pub(in crate::game) fn plugin_world_change(&mut self,id:ConnectionId,old:usize){
        if self.plugins.is_some()&&let Some(player)=self.player(id)&&player.level_index()!=old{
            let uuid=player.uuid();
            self.with_plugins(|vm,game|vm.changed_world(game,uuid,old));
        }
    }
}
