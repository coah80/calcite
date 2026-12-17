use std::net::SocketAddr;

use calcite_java::uuid::uuid_to_string;
use calcite_plugins::{Players,PlayerState,PlayerUpdate,Profiles};
use calcite_world::{StatKey,stat_types,stat_values,locate_stats,load_stats};

use super::Game;
use super::super::play::{Arena,PlayListener};

impl Game {
    pub(super) fn change_player<T>(&mut self,uuid:u128,apply:impl FnOnce(&mut PlayListener,&mut Arena)->T)->Option<T>{
        let id=self.player_by_uuid(uuid)?;
        self.player_suffers(id,apply)
    }
}

impl Players for Game{
    fn language(&self,id:u128)->Option<&str>{
        Some(self.player(self.player_by_uuid(id)?)?.language())
    }

    fn quit_message(&self,id:u128)->Option<calcite_plugins::Message>{
        let player=self.player(self.player_by_uuid(id)?)?;
        Some(calcite_plugins::Message::from_tag(&player.left_message(&self.scoreboard)))
    }

    fn kick_player(&mut self,id:u128,reason:&calcite_plugins::Message){
        if let Some(connection)=self.player_by_uuid(id){
            self.disconnect(connection,calcite_protocol::Component::Tag(super::component(reason)));
        }
    }

    fn client_address(&self,uuid:u128)->Option<SocketAddr>{
        Some(self.peers.get(&self.player_by_uuid(uuid)?)?.address)
    }

    fn active_effects(&self,uuid:u128)->Vec<calcite_plugins::PotionEffect>{
        if let Some(player)=self.player_by_uuid(uuid).and_then(|id|self.player(id)){return player.plugin_effects();}
        let Some(super::super::commands::Target::Entity(level,id))=self.target_by_uuid(uuid) else{return Vec::new()};
        let Some(mob)=self.entities[level].get(id).and_then(super::super::entities::mob::state) else{return Vec::new()};
        mob.living.effects.iter().map(|e|e.as_plugin_effect()).collect()
    }

    fn player_spawn(&mut self,uuid:u128,validate:bool)->Option<calcite_plugins::Location>{
        let config=if let Some(player)=self.player_by_uuid(uuid).and_then(|id|self.player(id)){
            player.respawn_config()?
        }else{super::super::play::saved_respawn(&self.saved_player(uuid)?.kept)?};
        let world=self.shared.world.level_index(&config.dimension)?;
        if !validate{
            return Some(calcite_plugins::Location{world,position:config.position.map(f64::from),rotation:[config.yaw,config.pitch]});
        }
        let size=self.shared.settings.play.poses.standing;
        let destination=crate::world::respawn::find_spawn_block(&mut self.shared.world,world,&config,false,size)?.arrival;
        Some(calcite_plugins::Location{world,position:destination.position,rotation:[destination.yaw,destination.pitch]})
    }

    fn state(&self,uuid:u128)->Option<PlayerState>{
        Some(self.player(self.player_by_uuid(uuid)?)?.plugin_state())
    }

    fn update_player(&mut self,id:u128,update:PlayerUpdate)->bool{
        let success=self.change_player(id,|player,arena|player.plugin_update(update,arena)).unwrap_or(false);
        if success&&matches!(update,PlayerUpdate::IgnoreSleep(_))
            &&let Some(player)=self.player_by_uuid(id).and_then(|id|self.player(id)){
            self.update_sleepers(player.level_index());
        }
        success
    }

    fn statistic(&mut self,uuid:u128,group:&str,entry:&str,write:Option<i32>)->Option<i32>{
        let kind=stat_types().id_of(group)?;
        let value=stat_values(kind).id_of(entry)?;
        let key=StatKey{kind,value};
        if let Some(player)=self.player_by_uuid(uuid).and_then(|id|self.player(id)){
            let current=player.statistic(key);
            if let Some(next)=write {
                let delta=next.checked_sub(current)?;
                self.change_player(uuid,|player,arena|player.change_statistic(group,entry,delta,arena))?;
                return Some(next);
            }
            return Some(current);
        }
        if write.is_some(){return None;}
        let name=self.profile_name(uuid).unwrap_or_default();
        let path=locate_stats(&self.shared.world.dir,&uuid_to_string(uuid),&name).ok()?;
        let file=load_stats(&path).ok()?;
        Some(file.stats.into_iter().find(|(stat,_)|*stat==key).map_or(0,|(_,value)|value))
    }

    fn tick_times(&self)->&[u64]{self.tick_times.samples()}

    fn average_tick_ms(&self)->f64{
        self.tick_times.average(self.tick_count) as f64/1_000_000.0
    }
}
