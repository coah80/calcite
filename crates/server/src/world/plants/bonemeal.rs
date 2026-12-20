use calcite_data::{BlockState, BonemealRule, tree_grower};
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::tree;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS};
use super::super::interaction::{NotPorted, is_true, with, with_bool};
use super::{AGE, known, number, with_number};

const STEM_MAX_AGE: usize = 7;
const BERRY_MAX_AGE: usize = 3;
const COCOA_MAX_AGE: usize = 2;
const PROPAGULE_MAX_AGE: usize = 4;
const HANGING: &str = "hanging";
const BERRIES: &str = "berries";
const SHELF_MUSHROOM_MAX_AGE: usize = 1;
const FUNGUS_ODDS: f64 = 0.4;
const HALF: &str = "half";
const WATERLOGGED: &str = "waterlogged";
const AZALEA: &str = "azalea";
const AZALEA_HEADROOM: i32 = 2;
const TREE_ODDS: f32 = 0.45;
const AGE_INCREASE: (i32, i32) = (2, 5);
const THIRD: usize = 3;
pub(super) const GROWTH_EVENT: i32 = 1505;
pub(super) const GROWTH_PARTICLES: i32 = 15;

fn between(random: &mut impl RandomSource, (min, max): (i32, i32)) -> usize {
    (random.next_int_bounded(max - min + 1) + min) as usize
}

fn propagule_grown(state: BlockState) -> bool {
    is_true(state, HANGING) && number(state, AGE) == PROPAGULE_MAX_AGE
}

impl Level {
    pub fn fertilize(&mut self, pos: Pos) -> Result<bool, NotPorted> {
        if !self.grow_crop(pos)? {
            return Ok(false);
        }
        self.level_event(GROWTH_EVENT, pos, GROWTH_PARTICLES);
        Ok(true)
    }

    pub fn grow_crop(&mut self, pos: Pos) -> Result<bool, NotPorted> {
        let state = self.block(pos);
        let rule = state.block().bonemeal_rule();
        if rule == BonemealRule::None || !self.valid_bonemeal_target(rule, state, pos)? {
            return Ok(false);
        }
        if self.bonemeal_success(rule, state) {
            let cause = self.plugin_events.bonemeal.replace(self.plugin_events.bonemeal.flatten());
            self.perform_bonemeal(rule, state, pos);
            self.plugin_events.bonemeal = cause;
        }
        Ok(true)
    }

    pub(super) fn valid_bonemeal_target(&mut self, rule: BonemealRule, state: BlockState, pos: Pos) -> Result<bool, NotPorted> {
        let [x, y, z] = pos;
        Ok(match rule {
            BonemealRule::Crop | BonemealRule::CropThird | BonemealRule::CropOne => number(state, AGE) < state.block().crop_max_age(),
            BonemealRule::Stem => number(state, AGE) != STEM_MAX_AGE,
            BonemealRule::SweetBerry => number(state, AGE) < BERRY_MAX_AGE,
            BonemealRule::Cocoa => number(state, AGE) < COCOA_MAX_AGE,
            BonemealRule::Propagule => !propagule_grown(state),
            BonemealRule::TallFlower => true,
            BonemealRule::Sapling => self.sapling_can_grow(state, pos),
            BonemealRule::Azalea => {
                let height = minimum_tree_height(AZALEA);
                self.is_inside_build_height(y + height + AZALEA_HEADROOM) && self.block([x, y + 1, z]).fluid_state().is_empty()
            }
            BonemealRule::TallGrass => {
                let Some(grown) = state.block().grown_by_bonemeal() else {
                    return Err(NotPorted);
                };
                can_survive(grown.default_state(), self, pos) && self.is_empty_block([x, y + 1, z]) && self.is_inside_build_height(y + 1)
            }
            BonemealRule::Grass | BonemealRule::Nylium => self.open_above(pos),
            BonemealRule::FeaturePlacer => self.feature_placer_can_grow(pos),
            BonemealRule::Mushroom => self.mushroom_can_grow(state, pos),
            BonemealRule::Netherrack => self.netherrack_can_grow(pos),
            BonemealRule::Seagrass => self.seagrass_can_grow(pos),
            BonemealRule::Fungus => self.fungus_can_grow(state, pos),
            BonemealRule::Bamboo => self.bamboo_can_grow(pos),
            BonemealRule::BambooSapling => self.open_above(pos),
            BonemealRule::GrowingHead => self.plant_head_can_grow(state, pos),
            BonemealRule::GrowingBody => self.plant_body_can_grow(state, pos),
            BonemealRule::Berries => !is_true(state, BERRIES),
            BonemealRule::SeaPickle => self.sea_pickle_can_grow(state, pos),
            BonemealRule::RootedDirt => self.block([x, y - 1, z]).is_air() && self.is_inside_build_height(y - 1),
            BonemealRule::GlowLichen => self.glow_lichen_can_spread(state, pos),
            BonemealRule::BigDripleaf => self.big_dripleaf_can_grow([x, y + 1, z]),
            BonemealRule::BigDripleafStem => self.big_dripleaf_stem_can_grow(state, pos),
            BonemealRule::MossyCarpet => self.mossy_carpet_can_grow(state, pos),
            BonemealRule::SpreadSelf => self.spreadable_neighbour(state, pos),
            BonemealRule::TallDryGrass => self.spreadable_neighbour(known().short_dry_grass, pos),
            BonemealRule::HangingMoss => self.hanging_moss_can_grow(state, pos),
            BonemealRule::MangroveLeaves => self.block([x, y - 1, z]).is_air(),
            BonemealRule::PitcherCrop => self.pitcher_can_grow(state, pos),
            BonemealRule::ShelfMushroom => number(state, AGE) < SHELF_MUSHROOM_MAX_AGE,
            BonemealRule::SmallDripleaf => self.small_dripleaf_has_other_half(state, pos),
            BonemealRule::FlowerBed | BonemealRule::ShortDryGrass => true,
            BonemealRule::None => false,
        })
    }

    fn sapling_can_grow(&mut self, state: BlockState, pos: Pos) -> bool {
        let Some(grower) = state.block().tree_grower() else {
            return false;
        };
        let features = if self.has_flowers(pos) && !grower.flower_trees.is_empty() { grower.flower_trees } else { grower.trees };
        let feature = super::trees::pick(features, &mut self.random);
        let mega = super::trees::pick(grower.mega_trees, &mut self.random);
        if feature.is_none() && mega.is_some() && self.two_by_two_saplings(state, pos).is_none() {
            return false;
        }
        let height = minimum_tree_height(grower.name);
        self.is_inside_build_height(pos[1] + height)
    }

    fn bonemeal_success(&mut self, rule: BonemealRule, state: BlockState) -> bool {
        match rule {
            BonemealRule::Mushroom => self.mushroom_succeeds(),
            BonemealRule::Fungus => f64::from(self.random.next_float()) < FUNGUS_ODDS,
            BonemealRule::Propagule if is_true(state, HANGING) => !propagule_grown(state),
            BonemealRule::Sapling | BonemealRule::Propagule | BonemealRule::Azalea => self.random.next_float() < TREE_ODDS,
            _ => true,
        }
    }

    pub(super) fn perform_bonemeal(&mut self, rule: BonemealRule, state: BlockState, pos: Pos) {
        let block = state.block();
        let age = number(state, AGE);
        let grown = match rule {
            BonemealRule::Crop | BonemealRule::CropThird | BonemealRule::CropOne => {
                let increase = match rule {
                    BonemealRule::CropOne => 1,
                    BonemealRule::CropThird => between(&mut self.random, AGE_INCREASE) / THIRD,
                    _ => between(&mut self.random, AGE_INCREASE),
                };
                block.crop_age_state(block.crop_max_age().min(age + increase))
            }
            BonemealRule::Stem => {
                let grown = with_number(state, AGE, STEM_MAX_AGE.min(age + between(&mut self.random, AGE_INCREASE)));
                self.grow_with(pos, grown, move |level, next| {
                    level.set_block(pos, next, UPDATE_CLIENTS);
                    if next.block() == block && number(next, AGE) == STEM_MAX_AGE { level.stem_random_tick(next, pos); }
                });
                None
            }
            BonemealRule::SweetBerry => Some(with_number(state, AGE, BERRY_MAX_AGE.min(age + 1))),
            BonemealRule::Cocoa => Some(with_number(state, AGE, age + 1)),
            BonemealRule::Propagule if is_true(state, HANGING) => Some(with_number(state, AGE, age + 1)),
            BonemealRule::Sapling | BonemealRule::Propagule => {
                self.advance_tree(state, pos);
                None
            }
            BonemealRule::Azalea => {
                if let Some(grower) = tree_grower(AZALEA) {
                    self.grow_tree(grower, state, pos);
                }
                None
            }
            BonemealRule::TallGrass => {
                if let Some(grown) = block.grown_by_bonemeal() {
                    self.place_double_plant(grown.default_state(), pos);
                }
                None
            }
            BonemealRule::TallFlower => {
                self.pop_resource(pos, ItemStack::new(block.item(), 1, Patch::default()));
                None
            }
            BonemealRule::Grass => {
                self.grow_grass(state, pos);
                None
            }
            BonemealRule::Mushroom => {
                self.grow_mushroom(state, pos);
                None
            }
            BonemealRule::Nylium | BonemealRule::FeaturePlacer => {
                self.place_from_above(state, pos);
                None
            }
            BonemealRule::Netherrack => {
                self.spread_nylium(pos);
                None
            }
            BonemealRule::Seagrass => {
                self.grow_seagrass(pos);
                None
            }
            BonemealRule::Berries => Some(with_bool(state, BERRIES, true)),
            BonemealRule::ShelfMushroom => Some(with_number(state, AGE, age + 1)),
            BonemealRule::MangroveLeaves => {
                self.set_block([pos[0], pos[1] - 1, pos[2]], with_bool(known().mangrove_propagule, HANGING, true), UPDATE_CLIENTS);
                None
            }
            BonemealRule::FlowerBed => self.grow_flower_bed(state, pos),
            _ => {
                self.perform_growth(rule, state, pos);
                None
            }
        };
        if let Some(grown) = grown {
            self.grow_block(pos, grown, UPDATE_CLIENTS);
        }
    }

    fn perform_growth(&mut self, rule: BonemealRule, state: BlockState, pos: Pos) {
        let [x, y, z] = pos;
        match rule {
            BonemealRule::Fungus => self.grow_fungus(state, pos),
            BonemealRule::Bamboo => self.bamboo_bonemeal(pos),
            BonemealRule::BambooSapling => self.grow_bamboo_sapling(pos),
            BonemealRule::GrowingHead => self.grow_plant_head(state, pos),
            BonemealRule::GrowingBody => self.grow_plant_body(state, pos),
            BonemealRule::SeaPickle => self.grow_sea_pickles(state, pos),
            BonemealRule::RootedDirt => {
                self.set_block([x, y - 1, z], known().hanging_roots, UPDATE_ALL);
            }
            BonemealRule::GlowLichen => self.spread_glow_lichen(state, pos),
            BonemealRule::BigDripleaf => self.grow_big_dripleaf(state, pos),
            BonemealRule::BigDripleafStem => self.grow_big_dripleaf_stem(state, pos),
            BonemealRule::SmallDripleaf => self.grow_small_dripleaf(state, pos),
            BonemealRule::MossyCarpet => self.grow_mossy_carpet(pos),
            BonemealRule::SpreadSelf => self.spread_to_neighbour(state, state.block().default_state(), pos),
            BonemealRule::TallDryGrass => self.spread_to_neighbour(known().short_dry_grass, known().short_dry_grass, pos),
            BonemealRule::ShortDryGrass => {
                self.set_block(pos, known().tall_dry_grass, UPDATE_ALL);
            }
            BonemealRule::HangingMoss => self.grow_hanging_moss(state, pos),
            BonemealRule::PitcherCrop => self.pitcher_bonemeal(state, pos),
            _ => {}
        }
    }

    fn place_double_plant(&mut self, state: BlockState, [x, y, z]: Pos) {
        for (pos, half) in [([x, y, z], "lower"), ([x, y + 1, z], "upper")] {
            let mut placed = with(state, HALF, half);
            if state.with_named(WATERLOGGED, "false").is_some() {
                placed = with(placed, WATERLOGGED, if self.block(pos).fluid().is_water() { "true" } else { "false" });
            }
            self.set_block(pos, placed, UPDATE_CLIENTS);
        }
    }
}

fn minimum_tree_height(grower: &str) -> i32 {
    tree_grower(grower)
        .and_then(|grower| grower.shortest)
        .and_then(tree::named)
        .map_or(0, |tree| tree.trunk.base_height)
}
