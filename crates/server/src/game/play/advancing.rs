

use crate::outbox::Outbox;
use super::PlayListener;
use super::advancements::{Broadcast, PendingReward, PlayerAdvancements, Rewards};
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send};

pub struct Granting<'a> {
    advancements: &'a mut PlayerAdvancements,
    rewards: Rewards<'a>,
}

impl Granting<'_> {
    pub fn grant(&mut self, advancement: u16) -> bool {
        self.advancements.grant(advancement, &mut self.rewards)
    }

    pub fn revoke(&mut self, advancement: u16) -> bool {
        self.advancements.revoke(advancement)
    }

    pub fn grant_criterion(&mut self, advancement: u16, criterion: usize) -> bool {
        self.advancements.grant_criterion(advancement, criterion, &mut self.rewards)
    }

    pub fn revoke_criterion(&mut self, advancement: u16, criterion: usize) -> bool {
        self.advancements.revoke_criterion(advancement, criterion)
    }

    pub fn flush(&mut self, show: bool) {
        if let Some(packet) = self.advancements.flush(show) {
            send(self.rewards.commands, packet);
        }
    }
}

impl PlayListener {
    pub fn change_advancements<T>(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
        change: impl FnOnce(&mut Granting) -> T,
    ) -> T {
        let (advancements, rewards) = self.rewards(commands, shared, board, announcements);
        let mut granting = Granting { advancements, rewards };
        let result = change(&mut granting);
        granting.advancements.refresh_listeners();
        result
    }

    pub fn take_pending_rewards(&mut self) -> (Vec<Box<str>>, Vec<PendingReward>) {
        self.advancements.take_pending_rewards()
    }

    pub fn reward_experience(&mut self, commands: &Outbox, shared: &Shared, board: &Scoreboard, reward: &PendingReward, announcements: &mut Vec<Broadcast>) {
        let (_, mut rewards) = self.rewards(commands, shared, board, announcements);
        rewards.give_experience(reward.experience);
    }

    pub fn announce_reward(&mut self, commands: &Outbox, shared: &Shared, board: &Scoreboard, reward: &PendingReward, announcements: &mut Vec<Broadcast>) {
        let (_, mut rewards) = self.rewards(commands, shared, board, announcements);
        match &reward.announcement {
            Some(Some(message)) => rewards.announcer.send(message, commands),
            Some(None) => {}
            None => rewards.announce(reward.definition()),
        }
    }

    pub fn flush_deferred_advancements(&mut self, commands: &Outbox) {
        if self.advancements.take_deferred_flush()
            && let Some(packet) = self.advancements.flush(true)
        {
            send(commands, packet);
        }
    }
}
