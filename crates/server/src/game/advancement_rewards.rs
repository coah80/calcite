use crate::outbox::Outbox;
use std::rc::Rc;

use calcite_data::recipes;
use calcite_loot::{EntityParams, NestedTable};

use super::commands::{FUNCTION_LEVEL, broadcast_inventory, play_pickup_sound};
use super::entities::Dropped;
use super::play::{Broadcast, PendingReward, PlayListener};
use super::scoreboard::Scoreboard;
use super::{Game, Listener, Shared};
use crate::messages::ConnectionId;


type RewardStep = fn(&mut PlayListener, &Outbox, &Shared, &Scoreboard, &PendingReward, &mut Vec<Broadcast>);

impl Game {
    pub(in crate::game) fn grant_pending_rewards(&mut self, id: ConnectionId) {
        let Some(player) = self.player_mut(id) else {
            return;
        };
        let (functions, mut pending) = player.take_pending_rewards();
        for function in &functions {
            self.run_reward_function(id, function);
        }
        if pending.is_empty() {
            return;
        }
        for reward in &mut pending {
            self.grant_reward(id, reward);
        }
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.flush_deferred_advancements(&peer.commands);
        }
    }

    fn grant_reward(&mut self, id: ConnectionId, reward: &mut PendingReward) {
        self.announce(id, &reward.before);
        self.advancement_events(id, reward);
        self.reward_step(id, reward, PlayListener::reward_experience);
        self.give_reward_loot(id, &reward.definition().rewards.loot);
        self.reward_step(id, reward, reward_recipes);
        if let Some(function) = &reward.definition().rewards.function {
            self.run_reward_function(id, function);
        }
        self.reward_step(id, reward, PlayListener::announce_reward);
    }

    fn reward_step(&mut self, id: ConnectionId, reward: &PendingReward, step: RewardStep) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        let mut announcements = Vec::new();
        step(player, &peer.commands, &self.shared, &self.scoreboard, reward, &mut announcements);
        self.announce(id, &announcements);
        self.grant_pending_rewards(id);
    }

    fn give_reward_loot(&mut self, id: ConnectionId, tables: &[NestedTable]) {
        let mut changed = false;
        for nested in tables {
            let Some(player) = self.player(id) else {
                return;
            };
            let (level, origin) = (player.level_index(), player.position());
            let Some(this) = self.loot_facts(crate::game::commands::Target::Player(id)) else {
                return;
            };
            let mut receiver = EntityParams { this, ..EntityParams::default() };
            self.resolve_loot_texts(&mut receiver);
            let drops = match nested {
                NestedTable::Named(name) => crate::uncaught::uncaught(self.shared.world.levels[level].chest_loot(&calcite_loot::loot_table_or_empty(name), origin, Some(&receiver))),
                NestedTable::Inline(table) => crate::uncaught::uncaught(self.shared.world.levels[level].chest_loot(table, origin, Some(&receiver))),
            };
            for mut stack in drops {
                let Some(player) = self.player_mut(id) else {
                    return;
                };
                if player.add_item(&mut stack) {
                    play_pickup_sound(self, id);
                    changed = true;
                } else {
                    self.drop_from_player(id, stack, Dropped::Owned);
                }
            }
        }
        if changed {
            broadcast_inventory(self, id);
            self.grant_pending_rewards(id);
        }
    }

    fn run_reward_function(&mut self, id: ConnectionId, name: &str) {
        let Some(function) = self.functions.library.function(name).cloned() else {
            return;
        };
        let Some(source) = self.player_source(id) else {
            return;
        };
        let mut source = (*source).clone();
        source.silent = true;
        source.permission = FUNCTION_LEVEL;
        self.execute_function(&function, Rc::new(source));
    }
}

fn reward_recipes(
    player: &mut PlayListener,
    commands: &Outbox,
    shared: &Shared,
    board: &Scoreboard,
    reward: &PendingReward,
    announcements: &mut Vec<Broadcast>,
) {
    let data = recipes();
    let rewarded: Vec<u16> = reward.definition().rewards.recipes.iter().filter_map(|name| data.id_of(name)).collect();
    player.award_recipes(commands, shared, board, &rewarded, announcements);
}
