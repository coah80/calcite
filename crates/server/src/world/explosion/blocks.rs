use std::sync::LazyLock;

use calcite_data::{AfterBreakRule, BlockState, Direction, ExplosionRule};
use calcite_items::ItemStack;
use calcite_random::{LegacyRandom, RandomSource};

use super::{Blast, BlastPositions, BlockInteraction, Cause};
use super::loot::Plans;
use crate::world::Level;
use crate::world::block_entities::ReleaseStatus;
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::drops::{after_break_experience, center};
use crate::world::interaction::Effect;
use crate::world::tnt::Primed;

const MAX_COMBINED_STACK: i32 = 16;
static RELEASERS: LazyLock<Vec<usize>> = LazyLock::new(|| {
    ["minecraft:tnt", "minecraft:creeper", "minecraft:wither_skull", "minecraft:wither", "minecraft:tnt_minecart"]
        .iter()
        .filter_map(|name| calcite_data::entity_type_id(name))
        .collect()
});
const FIRE_CHANCE: i32 = 3;

pub struct BlastRules {
    pub tnt_explodes: bool,
    pub block_drops: bool,
}

pub trait BlastSpawns {
    fn award(&mut self, random: &mut LegacyRandom, level: &Level, position: [f64; 3], amount: i32);

    fn prime(&mut self, level: &mut Level, primed: Primed);
}

struct Collected {
    pos: Pos,
    stack: ItemStack,
}

#[derive(Default)]
pub struct BlastDrops {
    collected: Vec<Collected>,
    first_open: usize,
    singles: [Option<(u32, usize)>; 2],
    plans: Plans,
}

fn add_or_append(drops: &mut BlastDrops, mut stack: ItemStack, pos: Pos) {
    let collected = &mut drops.collected;
    let single = stack.count == 1 && !stack.is_empty() && stack.patch.is_empty();
    if !single {
        drops.singles = [None; 2];
        if stack.is_empty() {
            drops.first_open = 0;
        }
    } else if let Some((_, index)) = drops.singles.iter().flatten().find(|(item, _)| *item == stack.item) {
        let open = &mut collected[*index].stack;
        if open.count < MAX_COMBINED_STACK && open.count < stack.max_stack_size() {
            open.count += 1;
            return;
        }
    }
    let mut unique = single;
    for (index, collector) in collected.iter_mut().enumerate().skip(drops.first_open) {
        if collector.stack.item == stack.item && collector.stack.count != MAX_COMBINED_STACK {
            unique = false;
        }
        if collector.stack.mergable_with(&stack) {
            collector.stack = collector.stack.merged_from(&mut stack, MAX_COMBINED_STACK);
        }
        if index == drops.first_open && collector.stack.count == MAX_COMBINED_STACK {
            drops.first_open += 1;
        }
        if stack.is_empty() {
            return;
        }
    }
    if unique {
        let index = drops.singles.iter().position(|slot| slot.is_none_or(|(item, _)| item == stack.item)).unwrap_or(0);
        drops.singles[index] = Some((stack.item, collected.len()));
    }
    collected.push(Collected { pos, stack });
}

impl Level {
    pub fn pop_blast_drops(&mut self, drops: BlastDrops) {
        for Collected { pos, stack } in drops.collected {
            self.pop_resource(pos, stack);
        }
    }

    fn award_blast_experience(&mut self, spawns: &mut dyn BlastSpawns, pos: Pos, amount: i32) {
        let mut random = std::mem::replace(&mut *self.random, LegacyRandom::new(0));
        spawns.award(&mut random, self, center(pos), amount);
        *self.random = random;
    }

    pub fn explosion_hit(&mut self, pos: Pos, state: BlockState, blast: &Blast, rules: &BlastRules, drops: &mut BlastDrops, spawns: &mut dyn BlastSpawns) {
        let rule = state.block().explosion_rule();
        let hive = rule == ExplosionRule::Beehive;
        if blast.interaction == BlockInteraction::TriggerBlock {
            if blast.triggers_blocks {
                self.trigger_by_explosion(pos, state);
            }
            if hive {
                self.queue_effect(Effect::AngerBees(pos));
            }
            return;
        }
        let block = state.block();
        if rule == ExplosionRule::CreakingHeart
            && let Some(amount) = self.creaking_heart_blasted(state, pos, blast.player_gathers)
            && rules.block_drops
        {
            self.award_blast_experience(spawns, pos, amount);
        }
        let tnt = rule == ExplosionRule::Tnt;
        if !tnt {
            if matches!(blast.cause, Some(Cause::Player(_))) {
                let amount = after_break_experience(block.after_break_rule(), &mut self.random);
                if amount > 0 && rules.block_drops {
                    self.award_blast_experience(spawns, pos, amount);
                }
            }
            if block.after_break_rule() == AfterBreakRule::Infestation {
                self.queue_effect(Effect::Infest(pos));
            }
            if hive && blast.source_kind.is_some_and(|kind| RELEASERS.contains(&kind)) {
                self.release_hive(pos, state, ReleaseStatus::Emergency, None);
            }
            let radius = (blast.interaction == BlockInteraction::DestroyWithDecay).then_some(blast.radius);
            if let Some(simple) = drops.plans.roll(self, state, radius) {
                if let Some(stack) = simple {
                    add_or_append(drops, stack, pos);
                }
            } else {
                for stack in self.explosion_loot(state, pos, blast.loot_breaker(), radius) {
                    add_or_append(drops, stack, pos);
                }
            }
        }
        self.set_block(pos, BlockState::AIR, UPDATE_ALL);
        if tnt && rules.tnt_explodes {
            let primed = self.exploded_tnt(pos, blast.cause.map(Cause::uuid));
            spawns.prime(self, primed);
        }
        if hive {
            self.queue_effect(Effect::AngerBees(pos));
        }
    }

    pub fn explosion_fire(&mut self, positions: &BlastPositions) {
        for pos in positions.iter() {
            if self.random.next_int_bounded(FIRE_CHANCE) == 0
                && self.block(pos).is_air()
                && self.block(Direction::Down.relative(pos)).is_solid_render()
            {
                let fire = self.fire_state(pos);
                self.ignite_block_from(pos, fire, "EXPLOSION", None, None);
            }
        }
    }
}
