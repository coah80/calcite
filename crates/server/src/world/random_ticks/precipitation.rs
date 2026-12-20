use calcite_data::{BlockState, PrecipitationRule};
use super::super::game_events::{BLOCK_CHANGE, Context};
use calcite_random::RandomSource;
use calcite_world::HeightmapKind;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::interaction::value;
use super::climate::Precipitation;
use super::{ChunkTickRules, known};

const LAYERS: &str = "layers";
const MAX_LAYERS: i32 = 8;
const CAULDRON_LEVEL: &str = "level";
const FULL_CAULDRON: &str = "3";
const RAIN_FILL_CHANCE: f32 = 0.05;
const SNOW_FILL_CHANCE: f32 = 0.1;

impl Level {
    pub(super) fn tick_precipitation(&mut self, [x, _, z]: Pos, rules: &ChunkTickRules) {
        let top = [x, self.height(HeightmapKind::MotionBlocking, x, z), z];
        let below = [x, top[1] - 1, z];
        if !self.precipitation_may_change(top, below, rules) {
            return;
        }
        let Some(biome) = self.biome_at(top) else {
            return;
        };
        let known = known();
        if self.should_freeze(biome, below) {
            self.form_block(below, known.ice, UPDATE_ALL);
        }
        if !self.weather.is_raining() {
            return;
        }
        if rules.max_snow_height > 0 && self.should_snow(biome, top) {
            let state = self.block(top);
            if state.block() == known.snow.block() {
                let layers = value(state, LAYERS).and_then(|layers| layers.parse::<i32>().ok()).unwrap_or(1);
                if layers < rules.max_snow_height.min(MAX_LAYERS) {
                    let grown = state.with_named(LAYERS, &(layers + 1).to_string()).unwrap_or(state);
                    self.form_with(top, grown, move |level, next| {
                        level.push_entities_up(state, next, top);
                        level.set_block(top, next, UPDATE_ALL);
                    });
                }
            } else {
                self.form_block(top, known.snow, UPDATE_ALL);
            }
        }
        let precipitation = self.precipitation(biome, below);
        if precipitation != Precipitation::None {
            let state = self.block(below);
            self.handle_precipitation(state, below, precipitation);
        }
    }

    fn precipitation_may_change(&self, top: Pos, below: Pos, rules: &ChunkTickRules) -> bool {
        let below_state = self.block(below);
        if below_state.fluid().is_water_source() && below_state.is_liquid_block() {
            return true;
        }
        if !self.weather.is_raining() {
            return false;
        }
        let top_state = self.block(top);
        let may_snow = rules.max_snow_height > 0 && (top_state.is_air() || top_state.block() == known().snow.block());
        may_snow || below_state.block().precipitation_rule() != PrecipitationRule::Ignore
    }

    fn handle_precipitation(&mut self, state: BlockState, pos: Pos, precipitation: Precipitation) {
        let known = known();
        let filled = match state.block().precipitation_rule() {
            PrecipitationRule::Ignore => return,
            PrecipitationRule::Cauldron => Some(match precipitation {
                Precipitation::Rain => known.water_cauldron,
                _ => known.powder_snow_cauldron,
            }),
            PrecipitationRule::RainCauldron => cycled(state, precipitation, Precipitation::Rain),
            PrecipitationRule::SnowCauldron => cycled(state, precipitation, Precipitation::Snow),
        };
        if !self.should_handle_precipitation(precipitation) {
            return;
        }
        if let Some(filled) = filled {
            self.set_block(pos, filled, UPDATE_ALL);
            let affected = (state.block().precipitation_rule() != PrecipitationRule::Cauldron).then_some(filled);
            self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, affected));
        }
    }

    fn should_handle_precipitation(&mut self, precipitation: Precipitation) -> bool {
        match precipitation {
            Precipitation::Rain => self.random.next_float() < RAIN_FILL_CHANCE,
            Precipitation::Snow => self.random.next_float() < SNOW_FILL_CHANCE,
            Precipitation::None => false,
        }
    }
}

fn cycled(state: BlockState, precipitation: Precipitation, fills_from: Precipitation) -> Option<BlockState> {
    let level = value(state, CAULDRON_LEVEL)?;
    if level == FULL_CAULDRON || precipitation != fills_from {
        return None;
    }
    let next = level.parse::<u8>().ok()? + 1;
    state.with_named(CAULDRON_LEVEL, &next.to_string())
}
