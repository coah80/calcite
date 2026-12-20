use std::sync::Arc;

use calcite_advancements::{AdvancementDefinition, AdvancementSet};
use calcite_data::recipes;

use super::{Broadcast, PlayerAdvancements, Rewards};

pub struct PendingReward {
    pub before: Vec<Broadcast>,
    pub experience: i32,
    pub announcement: Option<Option<calcite_nbt::Tag>>,
    set: Arc<AdvancementSet>,
    advancement: u16,
}

impl PendingReward {
    pub fn definition(&self) -> &AdvancementDefinition {
        self.set.get(self.advancement)
    }
}

impl Rewards<'_> {
    pub fn give_experience(&mut self, experience: i32) {
        if let Some(volume) = self.vitals.give_experience_points(experience, self.entity_data, self.age) {
            self.level_up(volume);
        }
    }

    pub fn announce(&mut self, definition: &AdvancementDefinition) {
        if let Some(message) = definition.display.as_ref().and_then(|display| self.announcer.message(display)) {
            self.announcer.send(&message, self.commands);
        }
    }
}

impl PlayerAdvancements {
    pub(super) fn reward(&mut self, advancement: u16, rewards: &mut Rewards) {
        let set = self.set.clone();
        let definition = set.get(advancement);
        let given = &definition.rewards;
        let hooks = &rewards.here.plugin_events.smp;
        if !hooks.done && !(hooks.xp && given.experience != 0) && self.pending.is_empty() && given.loot.is_empty() && (given.function.is_none() || rewards.executing) {
            rewards.give_experience(given.experience);
            let data = recipes();
            let rewarded: Vec<u16> = given.recipes.iter().filter_map(|name| data.id_of(name)).collect();
            self.unlock_recipes(&rewarded, rewards);
            self.queued_functions.extend(given.function.clone());
            rewards.announce(definition);
            return;
        }
        let before = std::mem::take(rewards.announcer.to_others);
        let experience = given.experience;
        let announcement = hooks.done.then(|| definition.display.as_ref().and_then(|d| rewards.announcer.message(d)));
        self.pending.push(PendingReward { before, set, advancement, experience, announcement });
    }

    pub fn take_pending_rewards(&mut self) -> (Vec<Box<str>>, Vec<PendingReward>) {
        (std::mem::take(&mut self.queued_functions), std::mem::take(&mut self.pending))
    }

    pub fn has_pending_rewards(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn has_reward_work(&self) -> bool {
        !self.pending.is_empty() || !self.queued_functions.is_empty()
    }

    pub fn defer_flush(&mut self) {
        self.deferred_flush = true;
    }

    pub fn take_deferred_flush(&mut self) -> bool {
        std::mem::take(&mut self.deferred_flush)
    }
}
