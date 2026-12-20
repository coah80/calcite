use calcite_java::date::JavaDate;
use calcite_plugins::{Ban, Location, Message, Profiles};
use calcite_protocol::play;
use super::super::commands::GAME_MODES;
use super::super::send;
use super::component;

use crate::messages::Profile;
use crate::players::{BanDetails, Cached};
use super::super::player_files;
use super::Game;

impl Game{
    pub(super) fn saved_player(&self,id:u128)->Option<calcite_world::SavedPlayer>{
        calcite_world::SavedPlayer::load(&player_files::player_path(&self.shared.world.dir,id)).ok()?
    }
}

fn record(name:&str,details:&BanDetails)->Ban {
    Ban {
        name:name.to_owned(), created:details.created().0, source:Some(details.source.clone()),
        expires:details.expires.map(|date|date.0), reason:details.reason.clone(),
    }
}

impl Profiles for Game {
    fn can_see(&self, viewer: u128, subject: u128) -> bool {
        let Some(viewer) = self.player_by_uuid(viewer).and_then(|id| self.player(id)) else { return true };
        viewer.profile.id == subject || self.subject_visibility(subject)
            .is_none_or(|(entity, default)| viewer.hidden_entities.visible(entity, default))
    }

    fn set_hidden(&mut self, viewer: u128, subject: u128, owner: usize, hidden: bool) -> bool {
        if viewer == subject { return false; }
        let Some(id) = self.player_by_uuid(viewer) else { return false };
        let Some((entity, default)) = self.subject_visibility(subject) else { return false };
        let Some(player) = self.player_mut(id) else { return false };
        if !player.hidden_entities.change(entity, subject, owner, hidden == default) { return false; }
        self.refresh_visibility(id, subject, hidden);
        true
    }

    fn release_hidden(&mut self, owner: usize) {
        let players = self.in_game().filter_map(|(id, player)| (!player.hidden_entities.is_empty()).then_some(id))
            .collect::<Vec<_>>();
        for id in players {
            let Some(player) = self.player_mut(id) else { continue };
            for subject in player.hidden_entities.release(owner) {
                if let Some((_, visible)) = self.subject_visibility(subject) {
                    self.refresh_visibility(id, subject, !visible);
                }
            }
        }
    }

    fn has_played_before(&self, uuid: u128) -> bool {
        self.player_by_uuid(uuid).and_then(|id| self.player(id))
            .map_or_else(|| player_files::player_path(&self.shared.world.dir, uuid).is_file(), |p| p.played_before)
    }

    fn profile_id(&mut self, name: &str, cached_only: bool) -> Option<u128> {
        if let Some(player) = self.player_by_name(name).and_then(|id| self.player(id)) {
            return Some(player.profile.id);
        }
        match self.shared.user_cache.cached(name) {
            Cached::Hit(profile) => Some(profile.id),
            Cached::Miss { .. } if !cached_only => Some(Profile::offline(name.to_owned()).id),
            Cached::Miss { .. } => None,
        }
    }

    fn profile_name(&mut self, id: u128) -> Option<String> {
        self.player_name(id).or_else(|| self.shared.user_cache.by_id(id).map(|p| p.name))
    }

    fn signed_property(&self,payload:&[u8],signature:&[u8])->bool{
        self.shared.services.validate_property(payload,signature)
    }

    fn profile_properties(&mut self,id:u128)->Vec<calcite_plugins::ProfileProperty>{
        if let Some(player)=self.player_by_uuid(id).and_then(|id|self.player(id)){
            return player.profile.properties.clone();
        }
        self.shared.user_cache.by_id(id).map(|profile|profile.properties).unwrap_or_default()
    }

    fn set_profile_properties(&mut self, id:u128, properties:Vec<calcite_plugins::ProfileProperty>) -> bool {
        let Some(player)=self.player_by_uuid(id).and_then(|id|self.player_mut(id)) else{return false};
        let mut entry=player.entry();
        entry.properties=&properties;
        let Ok(add)=play::player_info_add(&[entry]) else{return false};
        player.profile.properties=properties;
        let level=player.level_index();
        let entity=player.entity_id();
        let default=player.visible_by_default;
        let viewers=self.sights[level].reset_viewers(entity);
        let remove=play::remove_entities(&[entity]);
        for viewer in &viewers {send(&self.peers[viewer].commands,remove.clone());}
        let forget=play::player_info_remove(&[id]);
        for (viewer,player) in self.in_game(){
            if player.entity_id() != entity && !player.hidden_entities.visible(entity, default) { continue; }
            send(&self.peers[&viewer].commands,forget.clone());
            send(&self.peers[&viewer].commands,add.clone());
        }
        for viewer in viewers {self.update_player(level,entity,viewer);}
        true
    }

    fn player_directory(&self)->std::path::PathBuf{player_files::player_directory(&self.shared.world.dir)}

    fn saved_players(&self) -> Vec<u128> {
        player_files::saved_players(&self.shared.world.dir)
    }

    fn saved_location(&self, id: u128) -> Option<Location> {
        let world = &self.shared.world;
        let saved = self.saved_player(id)?;
        Some(Location {
            world: world.level_index(saved.dimension.as_deref()?)?,
            position: saved.position?,
            rotation: saved.rotation.unwrap_or_default(),
        })
    }

    fn played_time(&self, id: u128, first: bool) -> Option<i64> {
        let metadata = player_files::player_path(&self.shared.world.dir, id).metadata().ok()?;
        let time = if first { metadata.created().or_else(|_| metadata.modified()) } else { metadata.modified() };
        Some(time.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
    }

    fn is_banned(&self, id: u128) -> bool {
        self.shared.players.user_ban(id).is_some_and(|(_,details)|!details.expired(JavaDate::now()))
    }

    fn ban(&mut self, id: u128, ban: Ban) -> bool {
        let details = BanDetails::converted(Some(JavaDate(ban.created)), ban.source, ban.expires.map(JavaDate), ban.reason);
        self.shared.players.ban(&Profile { id, name: ban.name, properties: Vec::new() }, details)
    }

    fn pardon(&mut self, id: u128) -> bool {
        let Some(name) = self.shared.players.user_ban(id).map(|(name, _)| name.to_owned()) else { return false };
        self.shared.players.pardon(&Profile { id, name, properties: Vec::new() })
    }

    fn ban_entry(&self, id: u128) -> Option<Ban> {
        let (name, details) = self.shared.players.user_ban(id).filter(|(_, details)| !details.expired(JavaDate::now()))?;
        Some(record(name,details))
    }

    fn admin_profiles(&self,list:calcite_plugins::AdminList)->Vec<(u128,String)> {
        use calcite_plugins::AdminList;
        let players=&self.shared.players;
        let now=JavaDate::now();
        match list {
            AdminList::Operators=>players.op_entries().into_iter().map(|e|(e.user.id,e.user.name)).collect(),
            AdminList::Whitelist=>players.whitelist_entries().into_iter().map(|e|(e.id,e.name)).collect(),
            AdminList::Banned=>players.user_ban_entries().into_iter().filter(|e|!e.details.expired(now))
                .map(|e|(e.user.id,e.user.name.clone())).collect(),
        }
    }

    fn ip_ban(&self,ip:&str)->Option<Ban>{
        let details=self.shared.players.ip_ban(ip).filter(|details|!details.expired(JavaDate::now()))?;
        Some(record(ip,details))
    }

    fn ip_bans(&self)->Vec<Ban>{
        let now=JavaDate::now();
        self.shared.players.ip_bans().into_iter().filter(|(_,d)|!d.expired(now))
            .map(|(ip,d)|record(ip,d)).collect()
    }

    fn ban_ip(&mut self,ban:Ban){
        let details=BanDetails::converted(Some(JavaDate(ban.created)),ban.source,ban.expires.map(JavaDate),ban.reason);
        self.shared.players.ban_ip(&ban.name,details);
    }

    fn pardon_ip(&mut self,ip:&str){ self.shared.players.pardon_ip(ip); }

    fn is_whitelisted(&self, id: u128) -> bool {
        self.shared.players.is_whitelisted(id)
    }

    fn set_whitelisted(&mut self, id: u128, name: String, allowed: bool) {
        let profile = Profile { id, name, properties: Vec::new() };
        if allowed {
            self.shared.players.add_to_whitelist(&profile);
        } else {
            self.shared.players.remove_from_whitelist(&profile);
        }
    }

    fn online(&self) -> Vec<u128> {
        self.in_game().map(|(_, player)| player.profile.id).collect()
    }

    fn player_name(&self, uuid: u128) -> Option<String> {
        Some(self.player(self.player_by_uuid(uuid)?)?.profile.name.clone())
    }

    fn game_mode(&self, id: u128, previous: bool) -> Option<&'static str> {
        let player = self.player(self.player_by_uuid(id)?)?;
        let index = if previous { player.previous_game_mode()? as usize } else { usize::from(player.game_mode) };
        GAME_MODES.get(index).copied()
    }

    fn set_mode(&mut self, id: u128, mode: &str) -> bool {
        let Some(player) = self.player_by_uuid(id) else { return false };
        let Some(index) = GAME_MODES.iter().position(|value| value.eq_ignore_ascii_case(mode)) else { return false };
        self.set_game_mode(player, index as u8)
    }

    fn affects_spawning(&self, id: u128) -> bool {
        self.player_by_uuid(id).and_then(|id| self.player(id)).is_some_and(|player| player.affects_spawning)
    }

    fn set_affects_spawning(&mut self, id: u128, affects: bool) {
        if let Some(player) = self.player_by_uuid(id).and_then(|id| self.player_mut(id)) {
            player.affects_spawning = affects;
        }
    }

    fn update_list(&mut self, uuid: u128, name: Option<&Message>, order: i32) -> bool {
        let Some(player) = self.player_by_uuid(uuid).and_then(|id| self.player_mut(id)) else { return false };
        let tag = name.map(component);
        if player.list_order == order && player.list_name.as_deref() == tag.as_ref() { return true; }
        let Ok(packet) = play::player_info_list(uuid, tag.as_ref(), order) else { return false };
        player.list_order = order;
        player.list_name = tag.map(Box::new);
        self.broadcast(&packet);
        true
    }

    fn chat_completions(&self,uuid:u128,action:calcite_plugins::ChatCompletions,entries:&[&str])->bool{
        use calcite_plugins::ChatCompletions;
        let Some(id)=self.player_by_uuid(uuid)else{return false};
        let code=match action{ChatCompletions::Add=>0,ChatCompletions::Remove=>1,ChatCompletions::Set=>2};
        let Ok(packet)=play::custom_chat_completions(code,entries)else{return false};
        send(&self.peers[&id].commands,packet);
        true
    }

    fn tab_list(&self, uuid: u128, header: &Message, footer: &Message) -> bool {
        let Some(id) = self.player_by_uuid(uuid) else { return false };
        let Ok(packet) = play::tab_list(&component(header), &component(footer)) else { return false };
        send(&self.peers[&id].commands, packet);
        true
    }

    fn set_op(&mut self, id: u128, name: String, enabled: bool) {
        let profile = Profile { id, name, properties: Vec::new() };
        if self.change_operator(&profile, enabled) && !enabled {
            self.kick_unlisted_players();
        }
    }

    fn op_level(&self, uuid: u128) -> u8 {
        self.shared.players.op_level(uuid)
    }
}
