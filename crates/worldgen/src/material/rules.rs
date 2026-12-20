use std::cell::Cell;

use calcite_data::BlockState;
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::biome_manager::BiomeMask;
use crate::definition::{ConditionDef, ConditionId, material_conditions, material_rules, RuleDef, RuleId};
use crate::material::{Context, MaterialSystem};
use crate::mth::map_f64;
use crate::temperature::warm_enough_to_rain;

thread_local! {
    static STEPS: Cell<Vec<Step>> = const { Cell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
enum Step {
    Test { condition: ConditionId, fail: usize },
    Block(BlockState),
    Bandlands,
    OreVein(usize),
}

pub(super) struct Plan(Vec<Step>);

impl Drop for Plan {
    fn drop(&mut self) {
        self.0.clear();
        STEPS.set(std::mem::take(&mut self.0));
    }
}

impl Plan {
    pub(super) fn new(system: &MaterialSystem, masks: &[BiomeMask], possible: &BiomeMask) -> Self {
        let mut plan = Self(STEPS.take());
        plan.append(system, masks, possible, system.root);
        plan
    }

    fn append(&mut self, system: &MaterialSystem, masks: &[BiomeMask], possible: &BiomeMask, rule: RuleId) -> bool {
        match &material_rules()[usize::from(rule)] {
            RuleDef::Block(state) => {
                self.0.push(Step::Block(*state));
                true
            }
            RuleDef::Bandlands => {
                self.0.push(Step::Bandlands);
                true
            }
            RuleDef::Sequence(children) => children.iter().any(|&child| self.append(system, masks, possible, child)),
            RuleDef::Condition { if_true, then_run } => {
                let condition = *if_true;
                match verdict(masks, possible, condition) {
                    Verdict::Known(false) => false,
                    Verdict::Known(true) => self.append(system, masks, possible, *then_run),
                    verdict => {
                        let at = self.0.len();
                        self.0.push(Step::Test { condition, fail: 0 });
                        self.append(system, masks, possible, *then_run);
                        let fail = self.0.len();
                        if fail == at + 1 && matches!(verdict, Verdict::Test) {
                            self.0.pop();
                        } else {
                            self.0[at] = Step::Test { condition, fail };
                        }
                        false
                    }
                }
            }
            RuleDef::OreVein(def) => {
                self.0.push(Step::OreVein(system.ore_vein(*def)));
                false
            }
        }
    }
}

enum Verdict {
    Known(bool),
    Test,
    Required,
}

fn verdict(masks: &[BiomeMask], possible: &BiomeMask, condition: ConditionId) -> Verdict {
    let index = usize::from(condition);
    match &material_conditions()[index] {
        ConditionDef::Biome(_) if !possible.intersects(&masks[index]) => Verdict::Known(false),
        ConditionDef::Biome(_) if possible.is_within(&masks[index]) => Verdict::Known(true),
        ConditionDef::Biome(_) | ConditionDef::Temperature | ConditionDef::AbovePreliminarySurface => Verdict::Required,
        ConditionDef::Not(inner) => match verdict(masks, possible, *inner) {
            Verdict::Known(value) => Verdict::Known(!value),
            other => other,
        },
        _ => Verdict::Test,
    }
}

impl Context<'_, '_> {
    pub(crate) fn apply_span(&mut self) -> (Option<BlockState>, i32) {
        self.pending_ores.clear();
        let mut low = self.bottom_y;
        let block = self.apply(&mut low);
        for at in 0..self.pending_ores.len() {
            let slot = self.pending_ores[at];
            if let Some(y) = self.highest_ore_in(slot, [low, self.block_y - 1]) {
                low = y + 1;
            }
        }
        (block, low)
    }

    fn apply(&mut self, low: &mut i32) -> Option<BlockState> {
        let mut at = 0;
        while let Some(&step) = self.plan.0.get(at) {
            match step {
                Step::Test { condition, fail } => at = if self.test(condition, low) { at + 1 } else { fail },
                Step::Block(state) => return Some(state),
                Step::Bandlands => {
                    *low = self.block_y;
                    return Some(self.system.band(self.block_x, self.block_y, self.block_z));
                }
                Step::OreVein(slot) => {
                    if let Some(state) = self.ore_vein(slot, low) {
                        return Some(state);
                    }
                    at += 1;
                }
            }
        }
        None
    }

    fn ore_vein(&mut self, slot: usize, low: &mut i32) -> Option<BlockState> {
        let system = self.system;
        let vein = &system.ore_veins[slot];
        let density = self.ore_density_at(slot, self.block_y);
        if density <= 0.0 {
            self.pending_ores.push(slot);
            return None;
        }
        *low = self.block_y;
        let mut random = system.ore_random.at(self.block_x, self.block_y, self.block_z);
        if random.next_float() > density {
            return None;
        }
        let richness = self.ore_richness(slot);
        if random.next_float() < richness && self.sample(vein.filler_gap) < 0.0 {
            Some(if random.next_float() < vein.raw_ore_chance { vein.raw_ore } else { vein.ore })
        } else {
            Some(vein.filler)
        }
    }

    fn test(&mut self, condition: ConditionId, low: &mut i32) -> bool {
        let y = self.block_y;
        let (value, holds_down_to) = match &material_conditions()[usize::from(condition)] {
            ConditionDef::Biome(_) => {
                let biome = self.biome();
                let mask = &self.biome_masks[usize::from(condition)];
                let value = mask.has(biome);
                let mut bottom = y;
                while bottom > *low && mask.has(self.biome_at(bottom - 1)) == value {
                    bottom -= 1;
                }
                (value, bottom)
            }
            ConditionDef::NoiseThreshold { noise, min, max, is_3d } => {
                let value = self.noise(*noise, *is_3d, *low);
                (value >= *min && value <= *max, if *is_3d { y } else { i32::MIN })
            }
            ConditionDef::VerticalGradient { true_at_and_below, false_at_and_above, .. } => {
                let true_at = self.resolve(*true_at_and_below);
                let false_at = self.resolve(*false_at_and_above);
                if y <= true_at {
                    (true, i32::MIN)
                } else if y >= false_at {
                    (false, false_at)
                } else {
                    let probability = map_f64(f64::from(y), f64::from(true_at), f64::from(false_at), 1.0, 0.0);
                    let factory = self.system.gradient_randoms[usize::from(condition)]
                        .as_ref()
                        .expect("every reachable gradient is prepared");
                    (f64::from(factory.at(self.block_x, y, self.block_z).next_float()) < probability, y)
                }
            }
            ConditionDef::YAbove { anchor, surface_depth_multiplier, add_stone_depth } => {
                let threshold = self.resolve(*anchor) + self.surface_depth * surface_depth_multiplier;
                rising(y, *add_stone_depth, self.stone_above, threshold)
            }
            ConditionDef::Water { offset, surface_depth_multiplier, add_stone_depth } => {
                if self.water_height == i32::MIN {
                    (true, i32::MIN)
                } else {
                    let threshold = self.water_height + offset + self.surface_depth * surface_depth_multiplier;
                    rising(y, *add_stone_depth, self.stone_above, threshold)
                }
            }
            ConditionDef::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling } => {
                let surface_depth = if *add_surface_depth { self.surface_depth } else { 0 };
                let secondary = if *secondary_depth_range == 0 {
                    0
                } else {
                    map_f64(self.surface_secondary(), -1.0, 1.0, 0.0, f64::from(*secondary_depth_range)) as i32
                };
                let limit = 1 + offset + surface_depth + secondary;
                if *ceiling {
                    let value = self.stone_below <= limit;
                    (value, if value { i32::MIN } else { y - self.stone_below + limit + 1 })
                } else {
                    let value = self.stone_above <= limit;
                    (value, if value { y - (limit - self.stone_above) } else { i32::MIN })
                }
            }
            ConditionDef::Not(inner) => (!self.test(*inner, low), i32::MIN),
            ConditionDef::Hole => (self.surface_depth <= 0, i32::MIN),
            ConditionDef::Temperature => {
                let position = [self.block_x, y, self.block_z];
                (!warm_enough_to_rain(self.biome(), position, self.system.sea_level), y)
            }
            ConditionDef::Steep => (self.gradient_x <= -4 || self.gradient_z >= 4, i32::MIN),
            ConditionDef::AbovePreliminarySurface => {
                let level = self.min_surface_level();
                let value = y >= level;
                (value, if value { level } else { i32::MIN })
            }
        };
        *low = (*low).max(holds_down_to);
        value
    }
}

fn rising(y: i32, add_stone_depth: bool, stone_above: i32, threshold: i32) -> (bool, i32) {
    if add_stone_depth {
        return (y + stone_above >= threshold, i32::MIN);
    }
    let value = y >= threshold;
    (value, if value { threshold } else { i32::MIN })
}
