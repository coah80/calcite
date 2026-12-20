use calcite_data::{ItemUseRule, UseRule, item_interaction};
use calcite_protocol::play::{UseItemOnRequest, UseItemRequest};

use calcite_items::ItemStack;

use super::play::{BedRest, EntityRoom, Nearby, Placement, PlacementStage, PlayListener, Scores, UseAround, Used};
use super::sleepers::Dormitory;
use super::commands::{Target, View};
use super::entities::pick_result::pick_result;
use super::{Game, Listener, send};
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::blocks::Pos;

const PICK_BUFFER: f64 = 3.0;

enum Deferred {
    Nothing,
    Sign,
    Bed(BedRest),
}

impl Game {
    pub(super) fn tick_game_mode(&mut self, id: ConnectionId) {
        let mut others = Vec::new();
        let acted = match self.peers.get_mut(&id) {
            Some(peer) => match &mut peer.listener {
                Listener::Play(player) => {
                    let mut scores = Scores {
                        board: &mut self.scoreboard,
                        to_others: &mut others,
                    };
                    player.tick_client_load_timeout();
                    let acted = player.tick_game_mode(&peer.commands, &mut self.shared, &mut scores);
                    player.tick_demo(&peer.commands, self.shared.world.data.game_time);
                    acted
                }
                _ => false,
            },
            None => false,
        };
        if acted {
            self.flush_signals(id);
            self.broadcast_from(id, &others);
        }
    }

    pub(super) fn use_item_on(&mut self, id: ConnectionId, request: &UseItemOnRequest, now: u64) {
        match self.use_item_on_staged(id, request, now, None,None) {
            Deferred::Sign => self.use_sign(id, request, now),
            Deferred::Bed(rest) => self.lie_down_from_vehicle(id, request, now, rest),
            Deferred::Nothing => {}
        }
    }

    fn lie_down_from_vehicle(&mut self, id: ConnectionId, request: &UseItemOnRequest, now: u64, rest: BedRest) {
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        let held = self.player(id).map(|player| player.held_in(request.hand)).filter(|stack| !stack.is_empty());
        if self.shared.world.levels[level].plugin_events.smp.bed_enter && !self.bed_enter(id, level, &rest) {
            self.flush_signals(id);
            return self.continue_use_item_on(id, request, now, Used::Consume, held);
        }
        self.stop_player_riding(id);
        let roommates = self.roommates(id, level);
        let mut dormitory = Dormitory::new(&mut self.sleep_status[level], roommates);
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.fall_asleep(rest, &mut dormitory, &peer.commands, &mut self.shared, &mut scores);
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
        self.continue_use_item_on(id, request, now, Used::Success { to_self: true }, held);
    }

    pub(super) fn continue_use_item_on(&mut self, id: ConnectionId, request: &UseItemOnRequest, now: u64, used: Used, held: Option<ItemStack>) {
        self.use_item_on_staged(id, request, now, Some((used, held)),None);
    }

    fn use_item_on_staged(&mut self, id: ConnectionId, request: &UseItemOnRequest, now: u64, block_used: Option<(Used, Option<ItemStack>)>,approved:Option<Placement>) -> Deferred {
        let Some(level) = self.player(id).map(|player| player.level_index()) else {
            return Deferred::Nothing;
        };
        let mut decision=calcite_plugins::Interaction::default();
        if block_used.is_none(){
            let Some(peer)=self.peers.get_mut(&id) else{return Deferred::Nothing;};
            let Listener::Play(player)=&mut peer.listener else{return Deferred::Nothing;};
            if !player.check_block_use(request,now,&peer.commands,&self.shared){return Deferred::Nothing;}
            if self.shared.block_hooks.interacting{
                let uuid=player.uuid();
                let held=player.held_in(request.hand);
                let hit=calcite_plugins::BlockHit{
                    world:level,block:request.hit.pos,face:request.hit.direction.offset(),
                    cursor:Some(request.hit.cursor.map(f64::from)),
                };
                let input=calcite_plugins::Interact{left:false,offhand:request.hand==1,hit:Some(hit)};
                decision=self.with_plugins(|plugins,game|plugins.interact(game,uuid,input));
                let tick=self.shared.world.data.game_time;
                let Some(player)=self.player_mut(id)else{return Deferred::Nothing;};
                if player.level_index()!=level{return Deferred::Nothing;}
                if player.held_in(request.hand)!=held{decision=calcite_plugins::Interaction::CANCELLED;}
                let blocked=decision.item==calcite_plugins::Use::Deny||
                    (decision.block==calcite_plugins::Use::Deny&&decision.item!=calcite_plugins::Use::Allow);
                player.record_block_use(tick,request.hand,request.sequence,blocked);
                if blocked{calcite_plugins::Inventory::sync_inventory(self,uuid);}
            }
        }
        let players = self.building_blockers(level, &Aabb::of_block(request.hit.pos).inflate([2.0; 3]));
        self.refresh_sitting_cats(level);
        let bed = self.shared.world.levels[level].block(request.hit.pos).block().use_rule() == UseRule::Bed;
        let monsters = if bed { self.rest_blockers(level, request.hit.pos, self.player(id).map(|player| player.uuid())) } else { Vec::new() };
        let bed_villagers = if bed { self.bed_villagers(level, request.hit.pos) } else { Vec::new() };
        let mut others = Vec::new();
        let mut followups = Vec::new();
        let roommates = self.roommates(id, level);
        let leash = self.plan_leash_bind(level, id, request.hit.pos);
        let placing = self.plan_placing(level, id, request);
        let pickables = self.brush_pickables(id);
        let lectern_book = self.lectern_book(id, request.hand, request.hit.pos);
        let store_facts = self.store_facts(id, None, true);
        let mut nearby = Nearby {
            decision,
            placement:match approved{
                Some(plan)=>PlacementStage::Approved(plan),
                None if self.shared.block_hooks.placing=>PlacementStage::Check,
                None=>PlacementStage::Direct,
            },
            players: &players,
            monsters: &monsters,
            dormitory: Dormitory::new(&mut self.sleep_status[level], roommates),
            leash,
            placing,
            sign: false,
            threw: false,
            portal: None,
            bed_villagers: &bed_villagers,
            kicked: None,
            bed_rest: None,
        };
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: &mut others,
            };
            player.set_view_pickables(pickables);
            player.set_lectern_book(lectern_book);
            player.set_store_facts(store_facts);
            match block_used {
                None => player.handle_use_item_on(request, &mut nearby, &peer.commands, &mut self.shared, &mut scores, &mut followups),
                Some((used, held)) => {
                    player.continue_use_item_on(request, held.as_ref(), used, &mut nearby, &peer.commands, &mut self.shared, &mut scores);
                }
            }
            player.set_store_facts(super::play::StoreFacts::default());
        }
        let deferred = match nearby.bed_rest.take() {
            Some(rest) => Deferred::Bed(rest),
            None if nearby.sign => Deferred::Sign,
            None => Deferred::Nothing,
        };
        let portal = nearby.portal.take();
        let kicked = nearby.kicked.take();
        let (bound, tail) = (nearby.leash.bound, nearby.leash.tail);
        let placed = nearby.placing.placed.take().map(|entity| (entity, nearby.placing.hatched_at));
        if let PlacementStage::Prepared(plan)=nearby.placement{
            self.finish_placement(id,level,request,now,plan);
        }
        if let (Some(pos), Some(tail)) = (bound, tail) {
            self.bind_to_fence(level, id, pos, request.hand != 0);
            if let Some(peer) = self.peers.get_mut(&id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.finish_leash_bind(request, tail, &peer.commands, &self.shared);
            }
        }
        if let Some(placed) = placed {
            self.place_entity(level, id, request, placed);
            if let Some(peer) = self.peers.get_mut(&id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.resend_used_blocks(request, &peer.commands, &self.shared);
            }
        }
        if let Some(villager) = kicked {
            self.kick_out_of_bed(level, villager);
            if let Some(peer) = self.peers.get_mut(&id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.resend_used_blocks(request, &peer.commands, &self.shared);
            }
        }
        if let Some(used) = portal {
            self.spectate_portal(id, used);
            if let Some(peer) = self.peers.get_mut(&id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.finish_spectated_portal(request, level, &peer.commands, (&self.shared, &self.scoreboard));
            }
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
        for followup in followups {
            self.follow_up(id, followup);
        }
        deferred
    }

    fn finish_placement(&mut self,id:ConnectionId,level:usize,request:&UseItemOnRequest,now:u64,plan:Placement){
        let Some(player)=self.player(id)else{return};
        let uuid=player.uuid();
        let item=player.held_in(request.hand);
        let partner=crate::world::interaction::placement_partner(&self.shared.world.levels[level],plan.pos,plan.state);
        let previous=partner.map(|(p,_)|(p,self.shared.world.levels[level].block(p)));
        let placement=calcite_plugins::Placement{
            world:level,pos:plan.pos,against:request.hit.pos,offhand:request.hand==1,
            block:super::plugins::describe_block(plan.state),
            partner:partner.map(|(p,s)|(p,super::plugins::describe_block(s))),
        };
        let cancel=self.with_plugins(|plugins,game|plugins.cancel_placement(game,uuid,placement));
        let Some(player)=self.player(id).filter(|p|p.level_index()==level)else{return};
        let cancel=cancel||player.held_in(request.hand)!=item||previous.is_some_and(|(p,s)|self.shared.world.levels[level].block(p)!=s);
        if cancel{self.resync_action(id,level,&[plan.pos,partner.map_or(request.hit.pos,|(pos,_)|pos)]);}
        let used=if cancel{Used::Fail}else{Used::Pass};
        self.use_item_on_staged(id,request,now,Some((used,Some(item))),(!cancel).then_some(plan));
    }

    pub(super) fn use_item(&mut self, id: ConnectionId, request: &UseItemRequest, now: u64) {
        if self.shared.block_hooks.interacting{
            let tick=self.shared.world.data.game_time;
            let Some(player)=self.player_mut(id)else{return;};
            let uuid=player.uuid();
            let level=player.level_index();
            let held=player.held_in(request.hand);
            let cancelled=if let Some(denied)=player.paired_block_use(tick,request.hand,request.sequence){denied}else{
                let input=calcite_plugins::Interact{left:false,offhand:request.hand==1,hit:None};
                self.with_plugins(|plugins,game|plugins.interact(game,uuid,input)).item==calcite_plugins::Use::Deny
            };
            if cancelled||!self.player(id).is_some_and(|p|p.level_index()==level&&p.held_in(request.hand)==held){
                calcite_plugins::Inventory::sync_inventory(self,uuid);
                return;
            }
        }
        let Some(bucket_result) = self.review_bucket(id, request) else { return };
        self.forget_lost_hook(id);
        let steered = self.controlled_vehicle(id);
        let mut vehicle = steered.and_then(|(level, vehicle)| self.entities[level].take(vehicle));
        let mut others = Vec::new();
        let mut announcements = Vec::new();
        let mut followups = Vec::new();
        let room = self.use_room(id, request);
        let book = self.resolved_book(id, request.hand);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: &mut others,
            };
            let around = UseAround { steered: vehicle.as_deref_mut(), room: &room, book, bucket_result };
            player.handle_use_item(request, now, &peer.commands, &mut self.shared, &mut scores, &mut announcements, &mut followups, around);
        }
        if let (Some((level, _)), Some(vehicle)) = (steered, vehicle) {
            self.entities[level].restore(vehicle);
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
        self.announce(id, &announcements);
        for followup in followups {
            self.follow_up(id, followup);
        }
    }


    fn use_room(&self, id: ConnectionId, request: &UseItemRequest) -> EntityRoom {
        let Some(player) = self.player(id) else {
            return EntityRoom::default();
        };
        match item_interaction(player.held_in(request.hand).item).use_rule {
            ItemUseRule::PlaceOnWater => {
                let reach = player.block_interaction_range() + 2.0;
                EntityRoom { blockers: self.building_blockers(player.level_index(), &player.bounding_box(&self.shared).inflate([reach; 3])), ..EntityRoom::default() }
            }
            ItemUseRule::Bottle => EntityRoom { dragon_breath: self.dragon_breath_near(player.level_index(), player.bounding_box(&self.shared)), ..EntityRoom::default() },
            _ => self.boat_room(id, request),
        }
    }

    pub(super) fn pick_block(&mut self, id: ConnectionId, pos: Pos, include_data: bool) {
        let mut announcements = Vec::new();
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.pick_block((pos, include_data), &peer.commands, &self.shared, &self.scoreboard, &mut announcements);
        }
        self.announce(id, &announcements);
    }

    pub(super) fn pick_entity(&mut self, id: ConnectionId, entity: i32, include_data: bool) {
        let Some(player) = self.player(id) else {
            return;
        };
        let level = player.level_index();
        let eye = player.eye_position(&self.shared, true);
        if let Some(part) = self.entities[level].dragon_part(entity) {
            if part.removed || !player.within_interaction_range(&part.area, eye, PICK_BUFFER) {
                return;
            }
            let picked = self.entities[level].get(part.owner).and_then(pick_result);
            self.give_picked(id, picked);
            return;
        }
        let target = match self.entities[level].player_connection(entity) {
            Some(connection) => Target::Player(connection),
            None => Target::Entity(level, entity),
        };
        let Some(view) = self.view(target).filter(|_| self.entities[level].accessible(entity)) else {
            return;
        };
        if !player.within_interaction_range(&view.bounding_box(&self.shared), eye, PICK_BUFFER) {
            return;
        }
        let picked = match view {
            View::Entity(_, entity) => pick_result(entity),
            View::Player(_) => None,
        };
        let game_master = player.can_use_game_master_blocks(&self.shared);
        self.give_picked(id, picked);
        if include_data && game_master
            && let Some(source) = self.player_source(id)
        {
            self.print_for_avatar(&source, target);
        }
    }

    fn give_picked(&mut self, id: ConnectionId, picked: Option<ItemStack>) {
        let mut announcements = Vec::new();
        if let Some(picked) = picked.filter(|picked| !picked.is_empty())
            && let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.try_pick_item(picked, &peer.commands, &self.shared, &self.scoreboard, &mut announcements);
        }
        self.announce(id, &announcements);
    }

    pub(in crate::game) fn send_nearby(&self, level: usize, origin: ConnectionId, position: [f64; 3], range: f64, packet: &[u8]) {
        for (id, player) in self.in_game() {
            if id == origin || player.level_index() != level {
                continue;
            }
            let distance: f64 = position
                .iter()
                .zip(player.position())
                .map(|(from, to)| (from - to) * (from - to))
                .sum();
            if distance < range * range {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }
}
