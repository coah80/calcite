use crate::outbox::Outbox;
use calcite_data::attribute_ids::BLOCK_INTERACTION_RANGE;
use calcite_data::{BlockState, ItemPlaceRule, SignApplicator, UseItemRule, item_interaction};
use calcite_items::{ItemStack, Value};
use calcite_protocol::play::{self, UseItemOnRequest, pack_position};


use super::PlayListener;
use super::block_item::Used;
use super::chat::{compound, text};
use super::placing::hand_slot;
use super::scores::Scores;
use crate::game::Shared;
use crate::game::component::ClickEvent;
use crate::game::sounds::sound_id;
use crate::log;
use crate::text_filter::FilteredText;
use crate::world::Level;
use crate::world::block_entities::Sign;
use crate::world::block_entities::sign::TextSlot;
use crate::world::blocks::Pos;
use crate::world::game_events::{BLOCK_CHANGE, Context};
use crate::world::interaction::facing;
use crate::world::signs::{Editor, slot_facing};

const DYE: &str = "minecraft:dye";
const DYE_USE: &str = "minecraft:item.dye.use";
const GLOW_INK_USE: &str = "minecraft:item.glow_ink_sac.use";
const INK_USE: &str = "minecraft:item.ink_sac.use";
const WAX_ON: &str = "minecraft:item.honeycomb.wax_on";
const WAX_EVENT: i32 = 3003;
const CLICK_ACTIONS_DISABLED: &str = "sign.click_actions_disabled";
const FORMATTING_CODES: &str = "0123456789abcdefklmnor";
const SECTION_SIGN: char = '\u{a7}';

pub enum SignStep {
    Applied(SignApplied),
    TryEmptyHand,
    Pass,
}

pub struct SignApplied {
    pub item: u32,
    pub commands: Vec<String>,
}

pub struct SignClick {
    pub slot: TextSlot,
    pub commands: Vec<String>,
    pub clicked: bool,
}

impl PlayListener {
    pub fn sign_editor(&self, shared: &Shared) -> Editor {
        Editor {
            uuid: self.profile.id,
            eye: self.eye_position(shared, true),
            reach: self.attributes.value(BLOCK_INTERACTION_RANGE),
        }
    }

    pub fn use_item_on_sign(&mut self, request: &UseItemOnRequest, commands: &Outbox, shared: &mut Shared) -> SignStep {
        let hit = request.hit;
        let pos = hit.pos;
        let filtering = self.information.text_filtering;
        let level = &shared.world.levels[self.level];
        let state = level.block(pos);
        let Some(sign) = level.sign(pos) else {
            return SignStep::Pass;
        };
        let slot = slot_facing(state, pos, self.position());
        let held = self.inventory.item_by_slot(hand_slot(request.hand)).filter(|stack| !stack.is_empty()).cloned();
        let chains = held.as_ref().is_some_and(|stack| item_interaction(stack.item).place == ItemPlaceRule::HangingSign)
            && !(sign.waxed && sign.text(slot).has_any_click_commands(filtering));
        let hits_edge = match state.block().use_item_rule() {
            UseItemRule::CeilingHangingSign => hit.direction == calcite_data::Direction::Down,
            UseItemRule::WallHangingSign => facing(state).is_some_and(|facing| hit.direction.axis() != facing.axis()),
            _ => false,
        };
        if chains && hits_edge {
            return SignStep::Pass;
        }
        let applicator = held.as_ref().map_or(SignApplicator::None, |stack| item_interaction(stack.item).sign_applicator);
        if applicator == SignApplicator::None || !self.abilities.may_build() || sign.waxed || self.other_editing(sign) {
            return SignStep::TryEmptyHand;
        }
        let Some(stack) = held else {
            return SignStep::TryEmptyHand;
        };
        let can_apply = applicator == SignApplicator::Honeycomb || sign.text(slot).has_message(filtering);
        if !can_apply || !self.apply_to_sign(applicator, &stack, pos, slot, commands, shared) {
            return SignStep::TryEmptyHand;
        }
        let sign = shared.world.levels[self.level].sign(pos).cloned().unwrap_or_default();
        let commands_to_run = self.sign_commands(&sign, slot, commands);
        SignStep::Applied(SignApplied { item: stack.item, commands: commands_to_run })
    }

    fn apply_to_sign(
        &mut self,
        applicator: SignApplicator,
        stack: &ItemStack,
        pos: Pos,
        slot: TextSlot,
        commands: &Outbox,
        shared: &mut Shared,
    ) -> bool {
        let level = &mut shared.world.levels[self.level];
        let Some(text) = level.sign(pos).map(|sign| sign.text(slot).clone()) else {
            return false;
        };
        let applied = match applicator {
            SignApplicator::Dye => match stack.component(DYE) {
                Some(Value::Enum(color)) => level.update_sign_text(pos, slot, text.with_color(usize::from(*color))).then_some(DYE_USE),
                _ => None,
            },
            SignApplicator::GlowInk => level.update_sign_text(pos, slot, text.with_glowing(true)).then_some(GLOW_INK_USE),
            SignApplicator::Ink => level.update_sign_text(pos, slot, text.with_glowing(false)).then_some(INK_USE),
            SignApplicator::Honeycomb => level.wax_sign(pos).then(|| {
                level.level_event(WAX_EVENT, pos, 0);
                WAX_ON
            }),
            SignApplicator::None => None,
        };
        let Some(sound) = applied else {
            return false;
        };
        level.play_sound(sound_id(sound), pos, 1.0, 1.0);
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_sign_applicator(
        &mut self,
        request: &UseItemOnRequest,
        applied: &SignApplied,
        used_stack: &ItemStack,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        let pos = request.hit.pos;
        self.award_item_used(applied.item, commands, scores);
        let level = &mut shared.world.levels[self.level];
        let state = level.block(pos);
        level.block_game_event(BLOCK_CHANGE, pos, Context::of(Some(self.vibration_source()), Some(state)));
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        let slot = hand_slot(request.hand);
        if !self.has_infinite_materials()
            && let Some(mut stack) = self.inventory.item_by_slot(slot).cloned()
        {
            stack.count -= 1;
            self.inventory.set_item_by_slot(slot, Some(stack).filter(|stack| !stack.is_empty()));
        }
        self.item_used_on_block(pos, used_stack, commands, shared, scores.board);
        Used::Success { to_self: false }
    }

    pub fn click_sign(&mut self, pos: Pos, commands: &Outbox, shared: &Shared) -> Option<SignClick> {
        let level = &shared.world.levels[self.level];
        let sign = level.sign(pos)?;
        let slot = slot_facing(level.block(pos), pos, self.position());
        let clicked = sign.text(slot).messages(self.information.text_filtering).iter().any(|line| clicks(line.style.click_event.as_ref()));
        let to_run = self.sign_commands(sign, slot, commands);
        Some(SignClick { slot, commands: to_run, clicked })
    }

    pub fn finish_sign_click(&mut self, pos: Pos, click: &SignClick, commands: &Outbox, shared: &mut Shared, scores: &Scores) -> Used {
        let used = self.sign_click_used(pos, click, commands, shared);
        if used.consumes() {
            self.default_block_use(pos, commands, (shared, &*scores.board));
        }
        used
    }

    fn sign_click_used(&mut self, pos: Pos, click: &SignClick, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        let Some(sign) = level.sign(pos) else {
            return if click.clicked { Used::Success { to_self: true } } else { Used::Pass };
        };
        if sign.waxed {
            let sound = level.sign_fail_sound(pos);
            level.play_sound(sound_id(sound), pos, 1.0, 1.0);
            let mut effects = Vec::new();
            level.drain_events(&mut effects);
            self.apply_effects(commands, effects);
            return Used::Success { to_self: true };
        }
        if click.clicked {
            return Used::Success { to_self: true };
        }
        let editable = sign.text(click.slot).has_editable_text(self.information.text_filtering);
        if !self.other_editing(sign) && self.abilities.may_build() && editable {
            self.signal(super::Signal::OpenSign(pos,click.slot,false));
            return Used::Success { to_self: true };
        }
        Used::Pass
    }

    pub fn sign_placed(&mut self, pos: Pos, shared: &mut Shared) {
        let filtering = self.information.text_filtering;
        let editable = shared.world.levels[self.level]
            .sign(pos)
            .is_some_and(|sign| !sign.waxed && sign.front.has_editable_text(filtering));
        if editable {
            self.signal(super::Signal::OpenSign(pos,TextSlot::Front,true));
        }
    }

    pub(in crate::game) fn open_sign_editor(&mut self, pos: Pos, slot: TextSlot, commands: &Outbox, shared: &mut Shared) {
        let level = &mut shared.world.levels[self.level];
        if let Some(sign) = level.sign_mut(pos) {
            sign.editor = Some(self.profile.id);
        }
        let state = level.block(pos);
        self.send_in_order(commands, play::block_update(pack_position(pos), i32::from(state.id())));
        self.send_in_order(commands, play::open_sign_editor(pack_position(pos), slot.id()));
    }

    pub fn update_sign(&mut self, pos: Pos, lines: &[FilteredText], slot: i32, now: u64, shared: &mut Shared) {
        self.last_action = now;
        let filtering = self.information.text_filtering;
        let uuid = self.profile.id;
        let level = &mut shared.world.levels[self.level];
        let Some(sign) = level.sign_mut(pos) else {
            return;
        };
        if sign.waxed || sign.editor != Some(uuid) {
            log::warn(&format!("Player {} just tried to change non-editable sign", self.profile.name));
            return;
        }
        let slot = TextSlot::from_id(slot);
        let edited = sign.text(slot).edited(lines, filtering);
        *sign.text_mut(slot) = edited;
        sign.editor = None;
        level.sign_updated(pos);
        level.send_block_updated(pos);
    }

    fn other_editing(&self, sign: &Sign) -> bool {
        sign.editor.is_some_and(|editor| editor != self.profile.id)
    }

    fn sign_commands(&mut self, sign: &Sign, slot: TextSlot, commands: &Outbox) -> Vec<String> {
        let lines = sign.text(slot).messages(self.information.text_filtering);
        if !sign.op_features {
            if lines.iter().any(|line| clicks(line.style.click_event.as_ref())) {
                let message = compound(vec![("translate", text(CLICK_ACTIONS_DISABLED)), ("color", text("red"))]);
                self.send_in_order(commands, play::system_chat(&message, true));
            }
            return Vec::new();
        }
        lines
            .iter()
            .filter_map(|line| match &line.style.click_event {
                Some(ClickEvent::RunCommand(command)) => Some(command.clone()),
                _ => None,
            })
            .collect()
    }
}

fn clicks(event: Option<&ClickEvent>) -> bool {
    matches!(event, Some(ClickEvent::RunCommand(_) | ClickEvent::Custom { .. }))
}

pub fn can_hang_sign(level: &Level, state: BlockState, pos: Pos) -> bool {
    state.block().place_rule() != calcite_data::PlaceRule::WallHangingSign || crate::world::interaction::can_hang(level, state, pos)
}

pub(super) fn strip_formatting(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(character) = chars.next() {
        if character == SECTION_SIGN
            && let Some(&code) = chars.peek()
            && FORMATTING_CODES.contains(code.to_ascii_lowercase())
        {
            chars.next();
            continue;
        }
        out.push(character);
    }
    out
}
