use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play;

use super::super::sight::Signal;
use super::super::PlayListener;
use super::super::vibrations::{ITEM_INTERACT_FINISH, ITEM_INTERACT_START};
use super::consume::TICK_PARTICLES;
use super::{Held, Stage, UseContext, use_duration};
use super::super::menu::Acting;
use calcite_data::{ItemUseOnRule, ItemUseRule, item_interaction};
use crate::game::play::equipment::slot_packet;
use crate::game::send;

pub(super) const USE_COMPLETE_EVENT: u8 = 9;

pub struct Using {
    stack: ItemStack,
    remaining: i32,
}

pub fn uses_on_release(stack: &ItemStack) -> bool {
    item_interaction(stack.item).use_rule == ItemUseRule::Crossbow
}

impl PlayListener {
    pub fn is_using_item(&self) -> bool {
        self.entity_data.is_using_item()
    }

    pub fn used_item_hand(&self) -> EquipmentSlot {
        if self.entity_data.uses_off_hand() { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand }
    }

    pub(super) fn start_using_item(&mut self, slot: EquipmentSlot, stack: &ItemStack) {
        if stack.is_empty() || self.is_using_item() {
            return;
        }
        self.item_use.using = Some(Using {
            stack: stack.clone(),
            remaining: use_duration(stack),
        });
        self.signal(Signal::ToTrackers(play::set_equipment(self.entity_id, &[slot_packet(slot, Some(stack))])));
        self.entity_data.set_using_item(true);
        if stack.is_kinetic_weapon() {
            self.item_use.stabbed = Some(super::kinetic::KineticEnemies::default());
        }
        self.entity_data.set_using_off_hand(slot == EquipmentSlot::OffHand);
        if stack.interact_vibrations() {
            self.vibrate(ITEM_INTERACT_START);
        }
    }

    pub(in crate::game::play) fn tick_using_item(&mut self, context: &mut UseContext) {
        if !self.is_using_item() {
            return;
        }
        let hand = self.used_item_hand();
        let held = self.inventory.item_by_slot(hand).filter(|stack| !stack.is_empty()).cloned();
        let same = matches!((&held, &self.item_use.using), (Some(held), Some(using)) if held.is_same_item(&using.stack));
        match held {
            Some(held) if same => self.update_using_item(held, context),
            _ => self.stop_using_item(),
        }
    }

    fn update_using_item(&mut self, stack: ItemStack, context: &mut UseContext) {
        let Some(using) = &mut self.item_use.using else {
            return;
        };
        using.stack = stack.clone();
        let remaining = using.remaining;
        self.trigger(&mut context.arena(), |advancements, rewards| advancements.using_item(&stack, rewards));
        self.on_use_tick(&stack, remaining, context);
        let Some(using) = &mut self.item_use.using else {
            return;
        };
        using.remaining -= 1;
        if using.remaining == 0 && !uses_on_release(&stack) {
            self.complete_using_item(context);
        }
    }

    fn on_use_tick(&mut self, stack: &ItemStack, remaining: i32, context: &mut UseContext) {
        if uses_on_release(stack) {
            self.charge_crossbow(stack, remaining, context);
        }
        if item_interaction(stack.item).use_rule == ItemUseRule::Bundle {
            self.tick_bundle(stack, remaining, context);
        }
        if item_interaction(stack.item).use_on == ItemUseOnRule::Brush {
            self.tick_brush(stack, remaining, context);
        }
        if stack.is_kinetic_weapon() {
            self.item_use.kinetic_tick = Some(super::kinetic::KineticTick { ticks_used: use_duration(stack) - remaining, slot: self.used_item_hand() });
        }
        if let Some(consumable) = stack.consumable()
            && consumable.should_emit_particles_and_sounds(remaining)
        {
            self.emit_consume_effects(&consumable, stack, TICK_PARTICLES, context);
        }
    }

    fn complete_using_item(&mut self, context: &mut UseContext) {
        if self.item_use.using.is_none() || !self.is_using_item() {
            return;
        }
        let hand = self.used_item_hand();
        let Some(mut stack) = self.inventory.item_by_slot(hand).cloned() else {
            return;
        };
        if context.shared.inventory_hooks.consume && stack.consumable().is_some()
            && item_interaction(stack.item).use_rule != ItemUseRule::Spyglass
        {
            self.signal(Signal::Consume(hand, Box::new(stack), true));
            return;
        }
        send(context.commands, play::entity_event(self.entity_id, USE_COMPLETE_EVENT));
        let held = self.finish_using_item(&mut stack, context);
        if let Some(using) = &mut self.item_use.using {
            using.stack = stack.clone();
        }
        self.inventory.set_item_by_slot(hand, Some(stack).filter(|stack| !stack.is_empty()));
        if let Held::To(result) = held {
            self.set_item_slot(hand, Some(result).filter(|stack| !stack.is_empty()), context);
        }
        self.stop_using_item();
    }

    fn finish_using_item(&mut self, stack: &mut ItemStack, context: &mut UseContext) -> Held {
        let before = stack.clone();
        if item_interaction(stack.item).use_rule == ItemUseRule::Spyglass {
            self.stop_spyglass(context);
        }
        if stack.consumable().is_some() && item_interaction(stack.item).use_rule != ItemUseRule::Spyglass {
            self.on_consume(stack, context);
        }
        self.after_use(Held::Same, stack, &before, context.commands)
    }

    pub(in crate::game::play) fn release_using_item(&mut self, acting: &mut Acting) {
        let hand = self.used_item_hand();
        let held = self.inventory.item_by_slot(hand).filter(|stack| !stack.is_empty()).cloned();
        let remaining = self.item_use.using.as_ref().map(|using| using.remaining);
        if let (Some(mut held), Some(remaining)) = (held, remaining)
            && self.item_use.using.as_ref().is_some_and(|using| held.is_same_item(&using.stack))
        {
            let before = held.clone();
            let released = match item_interaction(held.item).use_rule {
                ItemUseRule::Bow => self.release_bow(&mut held, hand, remaining, acting),
                ItemUseRule::Trident => self.release_trident(&mut held, remaining, acting),
                ItemUseRule::Crossbow => self.crossbow_released(&held, remaining),
                ItemUseRule::Spyglass => {
                    let mut context = UseContext { commands: acting.commands, shared: acting.shared, scores: acting.scores, announcements: &mut acting.others, hearing: None, entities: None };
                    self.stop_spyglass(&mut context);
                    true
                }
                _ => false,
            };
            let converted = if released { self.after_use(Held::Same, &held, &before, acting.commands) } else { Held::Same };
            self.inventory.set_item_by_slot(hand, Some(held).filter(|stack| !stack.is_empty()));
            if let Held::To(result) = converted {
                let mut context = UseContext { commands: acting.commands, shared: acting.shared, scores: acting.scores, announcements: &mut acting.others, hearing: None, entities: None };
                self.set_item_slot(hand, Some(result).filter(|stack| !stack.is_empty()), &mut context);
            }
        }
        if let Some(held) = self.inventory.item_by_slot(hand).filter(|stack| uses_on_release(stack)).cloned()
            && self.item_use.using.as_ref().is_some_and(|using| held.is_same_item(&using.stack))
        {
            let mut context = UseContext { commands: acting.commands, shared: acting.shared, scores: acting.scores, announcements: &mut acting.others, hearing: None, entities: None };
            self.update_using_item(held, &mut context);
        }
        self.stop_using_item();
    }

    pub(in crate::game::play) fn item_blocking_with(&self) -> Option<ItemStack> {
        if !self.is_using_item() {
            return None;
        }
        let using = self.item_use.using.as_ref()?;
        let blocking = using.stack.attack_blocking()?;
        (use_duration(&using.stack) - using.remaining >= blocking.block_delay_ticks()).then(|| using.stack.clone())
    }

    pub(in crate::game::play) fn stop_using_item(&mut self) {
        let was_using = self.is_using_item();
        self.item_use.stabbed = None;
        self.entity_data.set_using_item(false);
        if was_using && self.item_use.using.as_ref().is_some_and(|using| using.stack.interact_vibrations()) {
            self.vibrate(ITEM_INTERACT_FINISH);
        }
        self.item_use.using = None;
    }
}
