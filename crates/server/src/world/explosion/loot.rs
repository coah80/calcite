use calcite_data::{Block, BlockState, DropsRule, item_interaction};
use calcite_items::{ItemStack, Patch};
use calcite_loot::{EntryKind, FunctionKind, IntProvider, Loot, LootCondition, LootEntry, LootFloat, LootTable, loot_tables, tool_matches};
use calcite_random::RandomSource;

use super::Level;

#[derive(Default)]
pub(super) struct Plans {
    tables: Option<Loot<[LootTable]>>,
    cached: Vec<(Block, Option<Plan>)>,
}

#[derive(Clone, Copy)]
struct Plan {
    index: usize,
    item: Option<u32>,
    survival: bool,
    decay: bool,
}

impl Plans {
    pub fn roll(&mut self, level: &mut Level, state: BlockState, radius: Option<f32>) -> Option<Option<ItemStack>> {
        let block = state.block();
        if state.has_block_entity() || block.drops_rule() == DropsRule::MovedBlock {
            return None;
        }
        let name = block.loot_table_name()?;
        let tables = loot_tables();
        if self.tables.as_ref().is_none_or(|old| !std::ptr::eq(&**old, &*tables)) {
            self.cached.clear();
            self.tables = Some(tables.clone());
        }
        let plan = match self.cached.iter().find(|(known, _)| *known == block) {
            Some((_, plan)) => *plan,
            None => {
                let index = tables.binary_search_by(|table| (*table.name).cmp(name)).ok()?;
                let plan = Plan::compile(index, &tables[index]);
                self.cached.push((block, plan));
                plan
            }
        }?;
        let pass = |draw: f32, radius: f32| draw <= 1.0 / radius;
        let survives = match &tables[plan.index].random_sequence {
            Some(key) => {
                let mut sequences = level.sequences.lock();
                let mut random = sequences.get(key, level.world_seed);
                radius.is_none_or(|r| !(plan.survival || plan.decay) || pass(random.next_float(), r))
            }
            None => radius.is_none_or(|r| !(plan.survival || plan.decay) || pass(level.random.next_float(), r)),
        };
        level.settle_unpacks();
        let item = plan.item.filter(|&item| (survives || plan.decay) && item_interaction(item).enabled);
        Some(item.map(|item| ItemStack::new(item, i32::from(survives), Patch::default())))
    }
}

impl Plan {
    fn compile(index: usize, table: &LootTable) -> Option<Self> {
        let mut plan = Self { index, item: None, survival: false, decay: false };
        if !table.modifier.is_empty() {
            return None;
        }
        if table.pools.is_empty() {
            return Some(plan);
        }
        let [pool] = &*table.pools else { return None };
        if !matches!(pool.rolls, IntProvider::Constant(1)) || !matches!(pool.bonus_rolls, LootFloat::Constant(0.0)) || !pool.modifier.is_empty() {
            return None;
        }
        plan.survival = match pool.condition.as_deref() {
            Some(LootCondition::SurvivesExplosion) => true,
            None => false,
            _ => return None,
        };
        let [entry] = &*pool.entries else { return None };
        let entry = match &entry.kind {
            EntryKind::Alternatives(children) if entry.condition.is_none() && entry.modifier.is_empty() => {
                let [first, second] = &**children else { return None };
                let Some(LootCondition::MatchTool(Some(test))) = first.condition.as_deref() else { return None };
                if tool_matches(test, &ItemStack::empty()) {
                    return None;
                }
                second
            }
            _ => entry,
        };
        plan.single(entry)?;
        Some(plan)
    }

    fn single(&mut self, entry: &LootEntry) -> Option<()> {
        if entry.weight <= 0 || entry.quality != 0 {
            return None;
        }
        match entry.condition.as_deref() {
            Some(LootCondition::SurvivesExplosion) if !self.survival => self.survival = true,
            None => {}
            _ => return None,
        }
        self.item = match entry.kind {
            EntryKind::Item(item) => Some(item),
            EntryKind::Empty => None,
            _ => return None,
        };
        match &*entry.modifier {
            [] => {}
            [function] if !self.survival && self.item.is_some() && function.condition.is_none()
                && matches!(function.kind, FunctionKind::ExplosionDecay) => self.decay = true,
            _ => return None,
        }
        Some(())
    }
}
