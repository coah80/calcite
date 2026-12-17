use calcite_data::FluidType;
use calcite_data::attribute_ids::{BLOCK_BREAK_SPEED, MINING_EFFICIENCY, SUBMERGED_MINING_SPEED};
use calcite_data::effect_ids::{CONDUIT_POWER, HASTE, MINING_FATIGUE};
use calcite_data::BlockState;
use calcite_items::{ItemStack, Value};

use super::PlayListener;

const TOOL: &str = "minecraft:tool";
const UNBREAKABLE_TIME: f32 = -1.0;
const CORRECT_TOOL_DIVISOR: f32 = 30.0;
const WRONG_TOOL_DIVISOR: f32 = 100.0;
const AIRBORNE_DIVISOR: f32 = 5.0;
const DIG_SPEED_STEP: f32 = 0.2;
const FATIGUE_BASE: f64 = 0.3;

pub struct Tool<'a> {
    rules: &'a [Value],
    default_speed: f32,
    pub damage_per_block: i32,
    pub breaks_in_creative: bool,
}

impl Tool<'_> {
    pub fn of(stack: &ItemStack) -> Option<Tool<'_>> {
        let tool = stack.component(TOOL)?;
        let Value::List(rules) = tool.field(0) else {
            return None;
        };
        Some(Tool {
            rules,
            default_speed: float(tool.field(1)).unwrap_or(1.0),
            damage_per_block: match tool.field(2) {
                Value::Int(damage) => *damage,
                _ => 1,
            },
            breaks_in_creative: !matches!(tool.field(3), Value::Bool(false)),
        })
    }

    pub fn mining_speed(&self, state: BlockState) -> f32 {
        self.rules
            .iter()
            .find_map(|rule| float(rule.field(1)).filter(|_| holder_set_contains(rule.field(0), state)))
            .unwrap_or(self.default_speed)
    }

    pub fn correct_for_drops(&self, state: BlockState) -> bool {
        self.rules
            .iter()
            .find_map(|rule| match rule.field(2) {
                Value::Bool(correct) if holder_set_contains(rule.field(0), state) => Some(*correct),
                _ => None,
            })
            .unwrap_or(false)
    }
}

fn float(value: &Value) -> Option<f32> {
    match value {
        Value::Float(value) => Some(*value),
        _ => None,
    }
}

pub fn holder_set_contains(set: &Value, state: BlockState) -> bool {
    let id = u32::from(state.block().id());
    match set {
        Value::Named(tag) => state.is_in_tag(tag),
        Value::List(entries) => entries.iter().any(|entry| matches!(entry, Value::Reference(block) if *block == id)),
        _ => false,
    }
}

pub(in crate::game) fn correct_tool(state:BlockState,item:Option<&ItemStack>)->bool{
    !state.block().requires_correct_tool()||item.and_then(Tool::of).is_some_and(|tool|tool.correct_for_drops(state))
}

impl PlayListener {
    pub(super) fn has_correct_tool_for_drops(&self, state: BlockState) -> bool {
        correct_tool(state,self.main_hand())
    }

    fn destroy_speed(&mut self, state: BlockState) -> f32 {
        let mut speed = self.main_hand().and_then(Tool::of).map_or(1.0, |tool| tool.mining_speed(state));
        if speed > 1.0 {
            speed += self.attributes.value(MINING_EFFICIENCY) as f32;
        }
        speed = self.with_dig_speed_effects(speed);
        speed *= self.attributes.value(BLOCK_BREAK_SPEED) as f32;
        if self.movement.wetness.contact.eyes_in(FluidType::is_water) {
            self.attributes.ensure(SUBMERGED_MINING_SPEED);
            speed *= self.attributes.value(SUBMERGED_MINING_SPEED) as f32;
        }
        if !self.movement.body.on_ground {
            speed /= AIRBORNE_DIVISOR;
        }
        speed
    }

    fn with_dig_speed_effects(&self, mut speed: f32) -> f32 {
        let haste = [HASTE, CONDUIT_POWER].map(|effect| self.effects.amplifier(effect));
        if haste.iter().any(Option::is_some) {
            let amplifier = haste.iter().map(|amplifier| amplifier.unwrap_or(0)).max().unwrap_or(0);
            speed *= 1.0 + (amplifier + 1) as f32 * DIG_SPEED_STEP;
        }
        if let Some(amplifier) = self.effects.amplifier(MINING_FATIGUE) {
            speed *= calcite_math::pow(FATIGUE_BASE, f64::from(amplifier + 1)) as f32;
        }
        speed
    }

    pub(super) fn destroy_progress(&mut self, state: BlockState) -> f32 {
        let time = state.block().destroy_time();
        if time == UNBREAKABLE_TIME {
            return 0.0;
        }
        let divisor = if self.has_correct_tool_for_drops(state) { CORRECT_TOOL_DIVISOR } else { WRONG_TOOL_DIVISOR };
        self.destroy_speed(state) / time / divisor
    }
}
