use std::collections::{HashMap, HashSet};

use calcite_protocol::play;

use super::super::commands::CommandSource;
use super::super::play::PlayListener;
use super::super::{ConnectionId, Game, Listener, send};

#[derive(Default)]
pub(in crate::game) struct HiddenEntities(HashMap<i32, (u128, HashSet<usize>)>);

impl HiddenEntities {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(in crate::game) fn contains(&self, entity: i32) -> bool {
        self.0.contains_key(&entity)
    }

    pub(super) fn change(&mut self, entity: i32, subject: u128, owner: usize, hidden: bool) -> bool {
        if hidden {
            let (_, owners) = self.0.entry(entity).or_insert_with(|| (subject, HashSet::new()));
            return owners.insert(owner) && owners.len() == 1;
        }
        if let Some((_, owners)) = self.0.get_mut(&entity) && owners.remove(&owner) && owners.is_empty() {
            self.0.remove(&entity);
            return true;
        }
        false
    }

    pub(super) fn release(&mut self, owner: usize) -> Vec<u128> {
        let mut shown = Vec::new();
        self.0.retain(|_, (uuid, owners)| {
            owners.remove(&owner);
            if owners.is_empty() { shown.push(*uuid); }
            !owners.is_empty()
        });
        shown
    }
}

impl Game {
    pub(in crate::game) fn visible_players(&self, source: &CommandSource) -> impl Iterator<Item = &PlayListener> {
        let viewer = self.source_player(source).and_then(|id| self.player(id));
        self.in_game().filter_map(move |(_, player)| {
            viewer.is_none_or(|v| !v.hidden_entities.contains(player.entity_id())).then_some(player)
        })
    }

    pub(in crate::game) fn forget_visibility(&mut self, entity: i32) {
        if self.plugins.is_none() { return; }
        for peer in self.peers.values_mut() {
            if let Listener::Play(player) = &mut peer.listener { player.hidden_entities.0.remove(&entity); }
        }
    }

    pub(super) fn refresh_visibility(&mut self, viewer: ConnectionId, subject: u128, hidden: bool) {
        let Some(view) = self.target_by_uuid(subject).and_then(|target| self.view(target)) else { return };
        let level = view.level();
        let entity = view.entity_id();
        let player = view.player();
        if !hidden && let Some(player) = player && let Ok(packet) = play::player_info_add(&[player.entry()]) {
            send(&self.peers[&viewer].commands, packet);
        }
        let remove = hidden && player.is_some();
        if self.player(viewer).is_some_and(|v| v.level_index() == level) {
            self.update_player(level, entity, viewer);
        }
        if remove { send(&self.peers[&viewer].commands, play::player_info_remove(&[subject])); }
    }
}

#[cfg(test)]
mod tests {
    use super::HiddenEntities;

    #[test]
    fn independent_owners_release_only_their_own_hides() {
        let mut hidden = HiddenEntities::default();
        assert!(hidden.change(1, 10, 2, true));
        assert!(!hidden.change(1, 10, 2, true));
        assert!(!hidden.change(1, 10, 3, true));
        assert!(!hidden.change(1, 10, 2, false));
        assert!(hidden.contains(1));
        assert!(hidden.change(2, 20, 2, true));
        assert_eq!(hidden.release(2), [20]);
        assert!(hidden.contains(1));
        assert_eq!(hidden.release(3), [10]);
        assert!(hidden.is_empty());
    }
}
