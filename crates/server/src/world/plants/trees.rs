use std::sync::LazyLock;

use calcite_data::{BlockState, Direction, TreeGrower};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::feature::defs::TreeDef;
use calcite_worldgen::feature::tree;

use super::super::{Level, LightReader};
use super::super::blocks::{Pos, UPDATE_CLIENTS};
use super::super::interaction::is_true;
use super::{AGE, number, with_number};
use crate::world::tags::block_tag;

const STAGE: &str = "stage";
const HANGING: &str = "hanging";
const FLOWERS: &str = "minecraft:flowers";
const GROWTH_LIGHT: i32 = 9;
const GROWTH_ODDS: i32 = 7;
const MAX_PROPAGULE_AGE: usize = 4;
const UPDATE_QUIETLY: u32 = 260;
const UPDATE_REMOVED_SAPLING: u32 = 818;
const TWO_BY_TWO: [[i32; 2]; 4] = [[0, 0], [1, 0], [0, 1], [1, 1]];

type Saplings = Vec<(BlockState, Pos)>;

const TREE_TYPES: &[(&str, &str)] = &[
    ("TREE", "oak"),
    ("BIG_TREE", "fancy_oak"),
    ("REDWOOD", "spruce"),
    ("TALL_REDWOOD", "pine"),
    ("BIRCH", "birch"),
    ("JUNGLE", "mega_jungle_tree"),
    ("SMALL_JUNGLE", "jungle_tree_no_vine"),
    ("COCOA_TREE", "jungle_tree"),
    ("JUNGLE_BUSH", "jungle_bush"),
    ("SWAMP", "swamp_oak"),
    ("RED_MUSHROOM", "huge_red_mushroom"),
    ("BROWN_MUSHROOM", "huge_brown_mushroom"),
    ("ACACIA", "acacia"),
    ("DARK_OAK", "dark_oak"),
    ("MEGA_REDWOOD", "mega_spruce"),
    ("MEGA_PINE", "mega_pine"),
    ("TALL_BIRCH", "super_birch_bees_0002"),
    ("CHORUS_PLANT", "chorus_plant"),
    ("CRIMSON_FUNGUS", "crimson_fungus_planted"),
    ("WARPED_FUNGUS", "warped_fungus_planted"),
    ("AZALEA", "azalea_tree"),
    ("MANGROVE", "mangrove"),
    ("TALL_MANGROVE", "tall_mangrove"),
    ("CHERRY", "cherry"),
    ("PALE_OAK", "pale_oak"),
    ("PALE_OAK_CREAKING", "pale_oak_creaking"),
    ("RED_POPLAR", "red_poplar"),
    ("ORANGE_POPLAR", "orange_poplar"),
    ("YELLOW_POPLAR", "yellow_poplar"),
];

fn tree_type(feature: &str) -> &'static str {
    let feature = feature.trim_start_matches("minecraft:").split("_bees").next().unwrap_or(feature);
    TREE_TYPES.iter().filter(|(_, name)| feature.starts_with(name)).max_by_key(|(_, name)| name.len()).map_or("TREE", |(kind, _)| *kind)
}

fn offset([x, y, z]: Pos, dx: i32, dz: i32) -> Pos {
    [x + dx, y, z + dz]
}

fn tree_def(feature: &str) -> &'static TreeDef {
    static TREES: LazyLock<Vec<(&'static str, &'static TreeDef)>> = LazyLock::new(|| {
        calcite_data::tree_growers()
            .iter()
            .flat_map(|grower| [grower.trees, grower.mega_trees, grower.flower_trees])
            .flatten()
            .map(|&(feature, _)| (feature, tree::named(feature).unwrap_or_else(|| panic!("{feature} is a ported tree"))))
            .collect()
    });
    TREES.iter().find(|(name, _)| *name == feature).map(|&(_, def)| def).expect("growers only grow their own trees")
}

pub(super) fn pick(features: &'static [(&'static str, i32)], random: &mut LegacyRandom) -> Option<&'static str> {
    let total: i32 = features.iter().map(|&(_, weight)| weight).sum();
    if total == 0 {
        return None;
    }
    let mut selection = random.next_int_bounded(total);
    for &(feature, weight) in features {
        if selection < weight {
            return Some(feature);
        }
        selection -= weight;
    }
    unreachable!("the selection is below the total weight")
}

impl Level {
    pub(in crate::world) fn sapling_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.max_local_raw_brightness(Direction::Up.relative(pos)) >= GROWTH_LIGHT
            && self.random.next_int_bounded(GROWTH_ODDS) == 0
        {
            self.advance_tree(state, pos);
        }
    }

    pub(in crate::world) fn propagule_random_tick(&mut self, state: BlockState, pos: Pos) {
        if !is_true(state, HANGING) {
            if self.random.next_int_bounded(GROWTH_ODDS) == 0 {
                self.advance_tree(state, pos);
            }
        } else if number(state, AGE) != MAX_PROPAGULE_AGE {
            self.set_block(pos, with_number(state, AGE, number(state, AGE) + 1), UPDATE_CLIENTS);
        }
    }

    pub(super) fn advance_tree(&mut self, state: BlockState, pos: Pos) {
        if number(state, STAGE) == 0 {
            self.set_block(pos, with_number(state, STAGE, 1), UPDATE_QUIETLY);
        } else if let Some(grower) = state.block().tree_grower() {
            self.grow_tree(grower, state, pos);
        }
    }

    pub(in crate::world) fn grow_tree(&mut self, grower: &TreeGrower, state: BlockState, pos: Pos) -> bool {
        if let Some(mega) = pick(grower.mega_trees, &mut self.random)
            && let Some(((dx, dz), saplings)) = self.two_by_two_saplings(state, pos)
        {
            if self.plugin_events.smp.tree { return self.preview_tree(mega, offset(pos, dx, dz), &saplings); }
            for &(_, at) in &saplings {
                self.remove_sapling(at);
            }
            if self.place_tree(mega, offset(pos, dx, dz)) {
                return true;
            }
            self.reset_saplings(&saplings);
            return false;
        }
        let features = if self.has_flowers(pos) && !grower.flower_trees.is_empty() { grower.flower_trees } else { grower.trees };
        let Some(feature) = pick(features, &mut self.random) else {
            return false;
        };
        if self.plugin_events.smp.tree { return self.preview_tree(feature, pos, &[(state, pos)]); }
        self.remove_sapling(pos);
        if self.place_tree(feature, pos) {
            return true;
        }
        self.reset_saplings(&[(state, pos)]);
        false
    }

    pub(crate) fn generate_tree(&mut self,kind:&str,pos:Pos)->bool {
        use calcite_worldgen::feature::{named_feature,place_on_any_level};
        let Some(&(_, feature)) = TREE_TYPES.iter().find(|(name, _)| *name == kind) else { return false };
        let Some(id)=named_feature(&format!("minecraft:{feature}"))else{return false};
        self.grow_feature(|level,random|place_on_any_level(id,level,random,pos))
    }
    fn preview_tree(&mut self, feature: &str, origin: Pos, saplings: &[(BlockState, Pos)]) -> bool {
        let def = tree_def(feature);
        self.capture_growth(tree_type(feature), origin, saplings, |level, random| tree::place(def, level, random, origin))
    }

    fn place_tree(&mut self, feature: &str, origin: Pos) -> bool {
        let def = tree_def(feature);
        self.grow_feature(|level, random| tree::place(def, level, random, origin))
    }

    pub(super) fn two_by_two_saplings(&self, state: BlockState, pos: Pos) -> Option<((i32, i32), Saplings)> {
        for dx in [0, -1] {
            for dz in [0, -1] {
                let saplings: Saplings = TWO_BY_TWO
                    .iter()
                    .map(|&[x, z]| {
                        let at = offset(pos, dx + x, dz + z);
                        (self.block(at), at)
                    })
                    .collect();
                if saplings.iter().all(|(sapling, _)| sapling.block() == state.block()) {
                    return Some(((dx, dz), saplings));
                }
            }
        }
        None
    }

    pub(super) fn has_flowers(&self, [x, y, z]: Pos) -> bool {
        let flowers = block_tag(FLOWERS);
        (x - 2..=x + 2).any(|x| (y - 1..=y + 1).any(|y| (z - 2..=z + 2).any(|z| flowers.contains(self.block([x, y, z])))))
    }

    fn remove_sapling(&mut self, pos: Pos) {
        let left = self.block(pos).fluid_block();
        self.set_block(pos, left, UPDATE_REMOVED_SAPLING);
    }

    fn reset_saplings(&mut self, saplings: &[(BlockState, Pos)]) {
        for &(state, pos) in saplings {
            self.set_block(pos, state, UPDATE_QUIETLY);
        }
    }
}
