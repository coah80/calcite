use crate::outbox::Outbox;
use calcite_data::effect_ids::{CONDUIT_POWER, HASTE, MINING_FATIGUE};
use calcite_items::{EquipmentSlot, ItemStack, Value};
use calcite_protocol::play;


use super::{Effects, PlayListener};
use super::sight::Signal;
use crate::game::send;

pub const MAIN_HAND: i32 = 0;
pub const OFF_HAND: i32 = 1;
pub const ATTACK_ANIMATION: &str = "minecraft:attack_animation";

#[derive(Clone, Copy)]
pub struct SwingAnimation {
    pub kind: usize,
    pub duration: i32,
}

impl SwingAnimation {
    pub const DEFAULT: SwingAnimation = SwingAnimation { kind: 1, duration: 6 };
}

#[derive(Default)]
pub struct Swinging {
    duration: Option<i32>,
    ticks: i32,
}

impl Swinging {
    pub fn start_if_able(&mut self, effects: &Effects, animation: SwingAnimation) -> bool {
        let duration = modified_duration(effects, animation);
        if let Some(current) = self.duration
            && self.ticks <= current / 2
            && self.ticks > 0
        {
            return false;
        }
        self.duration = Some(duration);
        self.ticks = 0;
        true
    }

    pub fn is_swinging(&self) -> bool {
        self.duration.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(duration) = self.duration {
            let ticks = self.ticks;
            self.ticks += 1;
            if ticks > duration {
                self.duration = None;
            }
        }
    }
}

fn modified_duration(effects: &Effects, animation: SwingAnimation) -> i32 {
    let haste = effects.amplifier(HASTE).into_iter().chain(effects.amplifier(CONDUIT_POWER)).max();
    match (haste, effects.amplifier(MINING_FATIGUE)) {
        (Some(amplifier), _) => animation.duration - (1 + amplifier),
        (None, Some(amplifier)) => animation.duration + (1 + amplifier) * 2,
        (None, None) => animation.duration,
    }
}

impl PlayListener {
    pub fn swing(&mut self, commands: &Outbox, hand: i32, animation: SwingAnimation) {
        self.swing_to(commands, hand, animation, true);
    }

    pub(in crate::game) fn swing_to(&mut self, commands: &Outbox, hand: i32, animation: SwingAnimation, to_self: bool) {
        if let Some(packet) = self.start_swing(hand, animation)
            && !self.combat.removed
        {
            self.signal(Signal::ToTrackers(packet.clone()));
            if to_self {
                send(commands, packet);
            }
        }
    }

    pub(super) fn punch(&mut self, now: u64, shared: &crate::game::Shared) {
        self.last_action = now;
        if shared.block_hooks.interacting {
            self.signal(Signal::Punch);
        } else if let Some(packet) = self.finish_punch() {
            self.signal(Signal::ToTrackers(packet));
        }
    }

    pub(in crate::game) fn finish_punch(&mut self) -> Option<Vec<u8>> {
        let animation = self
            .inventory
            .item_by_slot(EquipmentSlot::MainHand)
            .map_or(SwingAnimation::DEFAULT, |stack| animation_of(stack, ATTACK_ANIMATION));
        self.reset_attack_strength();
        self.start_swing(MAIN_HAND, animation)
    }

    pub(super) fn swing_with(&mut self, commands: &Outbox, hand: i32, animation: SwingAnimation, to_self: bool) {
        if let Some(packet) = self.start_swing(hand, animation) {
            self.signal(Signal::ToTrackers(packet.clone()));
            if to_self {
                self.send_in_order(commands, packet);
            }
            self.reset_attack_strength();
        }
    }

    fn start_swing(&mut self, hand: i32, animation: SwingAnimation) -> Option<Vec<u8>> {
        self.swinging.start_if_able(&self.effects, animation).then(|| {
            play::swing_animation(self.entity_id, hand, animation.kind as i32, animation.duration)
        })
    }
}

pub fn animation_of(stack: &ItemStack, component: &str) -> SwingAnimation {
    match stack.component(component) {
        Some(Value::Record(fields)) => match fields.as_slice() {
            [Value::Enum(kind), Value::Int(duration)] => SwingAnimation {
                kind: usize::from(*kind),
                duration: *duration,
            },
            _ => SwingAnimation::DEFAULT,
        },
        _ => SwingAnimation::DEFAULT,
    }
}
