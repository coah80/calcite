use calcite_math::JavaFloat;
use calcite_items::ItemStack;
use calcite_java::{JavaHash, JavaHashMap, identifier_hash};
use calcite_protocol::play;

use super::super::breaking::item_name;

const EMPTY_GROUP: &str = "minecraft:air";

#[derive(Clone, PartialEq, Eq)]
struct Group(String);

impl JavaHash for Group {
    fn java_hash(&self) -> i32 {
        identifier_hash(&self.0)
    }
}

struct Instance {
    start: i32,
    end: i32,
}

#[derive(Default)]
pub struct Cooldowns {
    entries: JavaHashMap<Group, Instance>,
    tick_count: i32,
}


pub fn cooldown_group(stack: &ItemStack) -> String {
    if stack.is_empty() {
        return EMPTY_GROUP.to_owned();
    }
    stack
        .use_cooldown()
        .and_then(|cooldown| cooldown.group)
        .unwrap_or_else(|| item_name(stack.item))
        .to_owned()
}

impl Cooldowns {
    pub fn is_on_cooldown(&self, stack: &ItemStack) -> bool {
        self.percent(stack) > 0.0
    }

    fn percent(&self, stack: &ItemStack) -> f32 {
        let Some(instance) = self.entries.get(&Group(cooldown_group(stack))) else {
            return 0.0;
        };
        let duration = (instance.end - instance.start) as f32;
        let remaining = instance.end as f32 - self.tick_count as f32;
        (remaining / duration).java_clamp(0.0, 1.0)
    }

    pub(super) fn remaining(&self, group: String) -> i32 {
        self.entries.get(&Group(group)).map_or(0, |entry| entry.end.saturating_sub(self.tick_count).max(0))
    }

    pub fn add(&mut self, group: String, ticks: i32) -> Vec<u8> {
        let packet = play::cooldown(&group, ticks);
        if ticks == 0 {
            self.entries.remove(&Group(group));
            return packet;
        }
        let instance = Instance {
            start: self.tick_count,
            end: self.tick_count.saturating_add(ticks),
        };
        self.entries.insert(Group(group), instance);
        packet
    }

    pub fn tick(&mut self) -> Vec<Vec<u8>> {
        self.tick_count += 1;
        let tick_count = self.tick_count;
        let ended: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, instance)| instance.end <= tick_count)
            .map(|(group, _)| group.0.clone())
            .collect();
        ended
            .into_iter()
            .map(|group| {
                self.entries.remove(&Group(group.clone()));
                play::cooldown(&group, 0)
            })
            .collect()
    }
}
