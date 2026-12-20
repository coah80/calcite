use super::play::{DigStart, Scores};
use super::{Game, Listener};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn hit_block_then_dig(&mut self, origin: ConnectionId, dig: &mut DigStart) {
        let Some(player)=self.player(origin)else{return;};
        let level=player.level_index();
        let uuid = player.uuid();
        let mut decision=calcite_plugins::Interaction::default();
        if self.shared.block_hooks.interacting{
            let hit=calcite_plugins::BlockHit{world:level,block:dig.pos,face:dig.direction.offset(),cursor:None};
            let input=calcite_plugins::Interact{left:true,offhand:false,hit:Some(hit)};
            decision=self.with_plugins(|plugins,game|plugins.interact(game,uuid,input));
            if !self.player(origin).is_some_and(|p|p.level_index()==level)
                ||self.shared.world.levels[level].block(dig.pos)!=dig.state{
                decision=calcite_plugins::Interaction::CANCELLED;
            }
            if decision.item==calcite_plugins::Use::Deny{calcite_plugins::Inventory::sync_inventory(self,uuid);}
        }
        if self.shared.inventory_hooks.damage && !dig.state.is_air()
            && decision.item != calcite_plugins::Use::Deny
            && (decision.block != calcite_plugins::Use::Deny || decision.item == calcite_plugins::Use::Allow)
            && let Some(player) = self.player_mut(origin)
        {
            let instant = player.instant_damage(dig.state);
            match self.with_plugins(|vm, game| vm.block_damage(game, uuid, level, dig.pos, dig.direction.offset(), instant)) {
                calcite_plugins::Change::Cancel => decision = calcite_plugins::Interaction::CANCELLED,
                calcite_plugins::Change::Replace(value) => dig.instant = Some(value),
                calcite_plugins::Change::Keep => {}
            }
            if !self.player(origin).is_some_and(|p| p.level_index() == level)
                || self.shared.world.levels[level].block(dig.pos) != dig.state
            {
                decision = calcite_plugins::Interaction::CANCELLED;
            }
        }
        if decision.block!=calcite_plugins::Use::Deny&&self.player(origin).is_some_and(|p|p.can_attack_block(dig,&self.shared)){
            self.player_hit_block(origin, dig.pos, dig.state);
        }
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.resume_destroying(dig, &peer.commands, &mut self.shared, &mut scores, decision);
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }

    pub(super) fn finish_block_break(&mut self,origin:ConnectionId,level:usize,pos:[i32;3],state:calcite_data::BlockState,xp:i32){
        let Some(id)=self.player(origin).map(|p|p.profile.id)else{return};
        let result=self.with_plugins(|plugins,game|plugins.break_block(game,id,level,pos,xp));
        let mut others=Vec::new();
        if let Some(peer)=self.peers.get_mut(&origin)
            && let Listener::Play(player)=&mut peer.listener
            && player.level_index()==level
        {
            let mut scores=Scores{board:&mut self.scoreboard,to_others:&mut others};
            player.finish_break(pos,state,result,&peer.commands,&mut self.shared,&mut scores);
        }
        self.flush_signals(origin);
        self.broadcast_from(origin,&others);
    }
}
