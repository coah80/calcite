use crate::outbox::Outbox;
use calcite_data::{Direction, ItemUseOnRule, UseItemRule, UseRule, item_interaction};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_java::double_to_string;
use calcite_protocol::play::UseItemOnRequest;


use super::block_item::Used;
use super::buckets::Filled;
use super::menu::{Drop, Outgoing};
use crate::game::entities::throw_movement;
use super::chatting::Followup;
use super::hanging::EntityPlan;
use super::leash_bind::LeashBind;
use super::scores::Scores;
use super::wear::Wear;
use super::swing::{MAIN_HAND, SwingAnimation, animation_of};
use super::{PlayListener, PortalUse, SPECTATOR};
use crate::game::Shared;
use crate::game::scoreboard::Scoreboard;
use crate::game::sleepers::Dormitory;
use crate::log;
use crate::physics::Aabb;
use crate::world::portal_kind::portal_kind;
use crate::world::interaction::{BlockUse, Effect, Hand, Outcome, use_item_on, use_without_item};

const REACH_BUFFER: f64 = 1.0;
const HIT_LIMIT: f64 = 1.0000001;
const INTERACT_ANIMATION: &str = "minecraft:interact_animation";
const CUSTOM_STAT: &str = "minecraft:custom";
const MAX_FOOD: i32 = 20;
const NO_ITEM: u32 = 0;

pub struct Nearby<'a> {
    pub decision: calcite_plugins::Interaction,
    pub placement:super::PlacementStage,
    pub players: &'a [Aabb],
    pub monsters: &'a [Aabb],
    pub dormitory: Dormitory<'a>,
    pub leash: LeashBind,
    pub placing: EntityPlan,
    pub sign: bool,
    pub portal: Option<PortalUse>,
    pub bed_villagers: &'a [(i32, Aabb)],
    pub kicked: Option<i32>,
    pub bed_rest: Option<super::sleeping::BedRest>,
    pub threw: bool,
}

pub fn hand_slot(hand: i32) -> EquipmentSlot {
    if hand == MAIN_HAND { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand }
}

pub fn interact_animation(stack: Option<&ItemStack>) -> SwingAnimation {
    stack.map_or(SwingAnimation::DEFAULT, |stack| animation_of(stack, INTERACT_ANIMATION))
}

impl PlayListener {
    pub fn check_block_use(&mut self,request:&UseItemOnRequest,now:u64,commands:&Outbox,shared:&Shared)->bool{
        let slot = hand_slot(request.hand);
        let stack = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty());
        if stack.is_some_and(|stack| !item_interaction(stack.item).enabled) {
            return false;
        }
        let hit = request.hit;
        let pos = hit.pos;
        if !self.within_block_reach(shared, pos, REACH_BUFFER) {
            return false;
        }
        let location = hit.location();
        let centered = (0..3).all(|axis| (location[axis] - (f64::from(pos[axis]) + 0.5)).abs() < HIT_LIMIT);
        if !centered {
            log::warn(&format!(
                "Rejecting UseItemOnPacket from {}: Location ({}, {}, {}) too far away from hit block BlockPos{{x={}, y={}, z={}}}.",
                self.profile.name,
                double_to_string(location[0]),
                double_to_string(location[1]),
                double_to_string(location[2]),
                pos[0],
                pos[1],
                pos[2]
            ));
            return false;
        }
        self.last_action = now;
        let level = &shared.world.levels[self.level];
        let (max_y, min_y) = (level.max_y(), level.min_y());
        if pos[1] > max_y {
            self.send_build_limit(commands, true, max_y);
            return false;
        }
        if pos[1] < min_y {
            self.send_build_limit(commands, false, min_y);
            return false;
        }
        if self.under_spawn_protection(shared, pos) {
            self.send_spawn_protection(commands, pos);
            self.resend_used_blocks(request,commands,shared);
            return false;
        }
        if self.movement.awaiting_position() || !self.may_interact(shared, pos) {
            self.send_build_limit(commands, true, max_y);
            self.resend_used_blocks(request,commands,shared);
            return false;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_use_item_on(
        &mut self,
        request: &UseItemOnRequest,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) {
        let stack = self.inventory.item_by_slot(hand_slot(request.hand)).filter(|stack| !stack.is_empty()).cloned();
        let used = if self.demo_refuses(commands) { Used::Pass } else { self.use_item_on(request, nearby, commands, shared, scores, followups) };
        if !nearby.placement.pending() && !nearby.sign && nearby.portal.is_none() && !nearby.threw && nearby.bed_rest.is_none() {
            self.any_block_used(request, stack.as_ref(), used, commands, (shared, scores.board));
            self.after_use_on(request, stack.as_ref(), used, nearby, commands, shared);
        }
        if nearby.placement.pending() || nearby.leash.bound.is_some() || nearby.placing.placed.is_some() || nearby.sign || nearby.portal.is_some() || nearby.kicked.is_some() || nearby.bed_rest.is_some() || nearby.threw {
            return;
        }
        self.resend_used_blocks(request, commands, shared);
    }

    pub fn finish_spectated_portal(&mut self, request: &UseItemOnRequest, from: usize, commands: &Outbox, places: (&Shared, &Scoreboard)) {
        let stack = self.inventory.item_by_slot(hand_slot(request.hand)).filter(|stack| !stack.is_empty()).cloned();
        self.any_block_used(request, stack.as_ref(), Used::Consume, commands, places);
        let level = &places.0.world.levels[from];
        self.resend_block(commands, level, request.hit.pos);
        self.resend_block(commands, level, request.hit.direction.relative(request.hit.pos));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn continue_use_item_on(
        &mut self,
        request: &UseItemOnRequest,
        stack: Option<&ItemStack>,
        block_used: Used,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) {
        let used = match block_used {
            Used::Pass => self.use_held_on(request.hit, hand_slot(request.hand), nearby, commands, shared, scores),
            used => used,
        };
        if nearby.placement.pending(){return;}
        self.any_block_used(request, stack, used, commands, (shared, scores.board));
        self.after_use_on(request, stack, used, nearby, commands, shared);
        if nearby.leash.bound.is_some() || nearby.placing.placed.is_some() {
            return;
        }
        self.resend_used_blocks(request, commands, shared);
    }

    fn any_block_used(&mut self, request: &UseItemOnRequest, stack: Option<&ItemStack>, used: Used, commands: &Outbox, places: (&Shared, &Scoreboard)) {
        if used.consumes() {
            let held = self.inventory.item_by_slot(hand_slot(request.hand)).filter(|held| stack.is_some_and(|stack| held.item == stack.item));
            let tool = held.cloned().unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()));
            self.any_block_use(request.hit.pos, &tool, commands, places);
        }
    }

    fn after_use_on(
        &mut self,
        request: &UseItemOnRequest,
        stack: Option<&ItemStack>,
        used: Used,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &Shared,
    ) {
        let hit = request.hit;
        let pos = hit.pos;
        let level = &shared.world.levels[self.level];
        let (max_y, min_y) = (level.max_y(), level.min_y());
        let animation = interact_animation(stack);
        if nearby.leash.bound.is_some() {
            nearby.leash.tail = Some((request.hand, animation));
            return;
        }
        let attempt = stack.is_some_and(|stack| placement_attempt(stack) && !self.item_use.is_on_cooldown(stack));
        let direction = hit.direction;
        if direction == Direction::Up && !used.consumes() && pos[1] >= max_y && attempt {
            self.send_build_limit(commands, true, max_y);
        } else if let Used::Success { to_self } = used {
            self.swing_with(commands, request.hand, animation, to_self);
        }
        if !used.consumes() && attempt {
            if direction == Direction::Up && pos[1] >= max_y {
                self.send_build_limit(commands, true, max_y);
            } else if direction == Direction::Down && pos[1] <= min_y {
                self.send_build_limit(commands, false, min_y);
            }
        } else if let Used::Success { to_self } = used {
            self.swing_with(commands, request.hand, animation, to_self);
        }
    }

    fn use_item_on(
        &mut self,
        request: &UseItemOnRequest,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> Used {
        let hit = request.hit;
        let state = shared.world.levels[self.level].block(hit.pos);
        if !state.block().is_enabled() {
            return Used::Fail;
        }
        if nearby.decision.block==calcite_plugins::Use::Deny{
            if self.game_mode==SPECTATOR||nearby.decision.item!=calcite_plugins::Use::Allow{return Used::Fail;}
            return self.use_held_on(hit,hand_slot(request.hand),nearby,commands,shared,scores);
        }
        if self.game_mode == SPECTATOR {
            let used = self.spectate_menu_block(state, hit.pos, commands, shared, scores, followups);
            if let (Used::Pass, Some(kind)) = (used, portal_kind(state)) {
                nearby.portal = Some(PortalUse { kind, entry: hit.pos });
                return Used::Consume;
            }
            return used;
        }
        let slot = hand_slot(request.hand);
        let holding = self.main_hand().is_some() || self.offhand().is_some();
        let suppressed = self.entity_data.shift_key_down() && holding;
        if !suppressed && is_sign(state) {
            nearby.sign = true;
            return Used::Pass;
        }
        if !suppressed {
            let held = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned();
            let offhand = self.offhand().cloned();
            let user = (state.block().use_item_rule() == UseItemRule::Composter).then(|| self.loot_facts(shared));
            let hand = Hand {
                user: user.as_ref(),
                held: held.as_ref(),
                hit,
                looking: self.looking(),
                secondary: self.entity_data.shift_key_down(),
                offhand: offhand.as_ref(),
                face: hit.direction,
                hit_height: f64::from(hit.cursor[1]),
                location: hit.location(),
                position: self.position(),
                may_build: self.abilities.may_build(),
                game_master: self.can_use_game_master_blocks(shared),
                can_eat: self.abilities.invulnerable() || self.food.level() < MAX_FOOD,
                main: request.hand == MAIN_HAND,
                source: Some(self.vibration_source()),
            };
            let used_stack = held.clone().unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()));
            let mut effects = Vec::new();
            let block_use = match use_item_on(&mut shared.world.levels[self.level], state, hit.pos, &hand, &mut effects) {
                Ok(BlockUse::PlayerSide) => Ok(self.use_item_on_block(state, hit, slot, commands, shared, scores)),
                other => other,
            };
            match block_use {
                Err(_) => return Used::Fail,
                Ok(BlockUse::Threw(thrown)) => {
                    self.fail_use_item_on(request.hand, request.sequence, &thrown.line());
                    nearby.threw = true;
                    return Used::Fail;
                }
                Ok(BlockUse::Used(outcome)) => {
                    let used = self.block_used(outcome, slot, effects, commands, shared, scores, followups);
                    self.item_used_on_block(hit.pos, &used_stack, commands, shared, scores.board);
                    return used;
                }
                Ok(BlockUse::Consumed) => {
                    self.item_used_on_block(hit.pos, &used_stack, commands, shared, scores.board);
                    return Used::Consume;
                }
                Ok(BlockUse::TryEmptyHand) if request.hand == MAIN_HAND => {
                    let used = 'empty: {
                        if state.block().use_rule() == UseRule::Bed {
                            break 'empty Some(self.use_bed(state, hit.pos, nearby, commands, shared, scores));
                        }
                        if let Some(used) = self.use_menu_block(state, hit.pos, commands, shared, scores, followups) {
                            break 'empty Some(used);
                        }
                        if state.block().use_rule() == UseRule::CommandBlock
                            && let Some(used) = self.open_command_block(hit.pos, commands, shared)
                        {
                            break 'empty Some(used);
                        }
                        if state.block().use_rule() == UseRule::Fence {
                            let used = self.bind_leashes(hit.pos, &mut nearby.leash, shared);
                            if used.consumes() {
                                break 'empty Some(used);
                            }
                        }
                        let looking = self.looking().direction();
                        let level = &mut shared.world.levels[self.level];
                        match use_without_item(level, state, hit.pos, looking, &hand, &mut effects) {
                            Ok(BlockUse::Used(outcome)) => break 'empty Some(self.block_used(outcome, slot, effects, commands, shared, scores, followups)),
                            Ok(BlockUse::Consumed) => break 'empty Some(Used::Consume),
                            Ok(BlockUse::PlayerSide) => break 'empty Some(self.use_charged_anchor(hit.pos, commands, shared)),
                            Ok(_) => {}
                            Err(_) => break 'empty Some(Used::Fail),
                        }
                        None
                    };
                    if let Some(used) = used {
                        if used.consumes() {
                            self.default_block_use(hit.pos, commands, (shared, scores.board));
                        }
                        return used;
                    }
                }
                Ok(_) => {}
            }
        }
        if nearby.decision.item==calcite_plugins::Use::Deny{return Used::Fail;}
        self.use_held_on(hit, slot, nearby, commands, shared, scores)
    }

    #[allow(clippy::too_many_arguments)]
    fn block_used(
        &mut self,
        outcome: Outcome,
        slot: EquipmentSlot,
        effects: Vec<Effect>,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> Used {
        self.apply_effects(commands, effects);
        if let Some(stat) = outcome.stat {
            self.award_named_stat(CUSTOM_STAT, stat, 1, commands, scores);
        }
        if let Some((nutrition, saturation)) = outcome.eats {
            self.eat(nutrition, saturation, shared);
        }
        if outcome.consumes_held && !self.abilities.instabuild()
            && let Some(mut stack) = self.inventory.item_by_slot(slot).cloned()
        {
            stack.count -= 1;
            self.inventory.set_item_by_slot(slot, (stack.count > 0).then_some(stack));
        }
        if let Some(reshaped) = outcome.reshapes {
            self.inventory.set_item_by_slot(slot, Some(reshaped));
        }
        let mut emptied = false;
        if let Some(fill) = outcome.fills
            && let Some(stack) = self.inventory.item_by_slot(slot).cloned()
        {
            let held = match self.filled_result_with(stack, fill.filled, fill.rule, commands, followups).0 {
                Filled::Kept(kept) => Some(kept),
                Filled::Transformed(filled) => {
                    emptied = true;
                    Some(filled)
                }
                Filled::Pass | Filled::Fail => None,
            };
            if let Some(held) = held {
                self.inventory.set_item_by_slot(slot, Some(held));
            }
        }
        let used = outcome.item_used.map(|item| if emptied && outcome.used_after_fill { NO_ITEM } else { item });
        if outcome.wears > 0 && !self.has_infinite_materials() {
            self.hurt_equipped(slot, outcome.wears, &mut Wear { shared, commands, scores });
        }
        if let Some(item) = used {
            self.award_item_used(item, commands, scores);
        }
        if let Some(mut given) = outcome.gives
            && !self.add_item(&mut given)
        {
            self.swing_to(commands, MAIN_HAND, SwingAnimation::DEFAULT, false);
            let delta = throw_movement(self);
            followups.push(Followup::Replay(vec![Outgoing::Drop(Drop {
                stack: given,
                delta,
                from_hand: false,
            })]));
        }
        Used::Success { to_self: outcome.server_swing }
    }

    pub(super) fn offhand(&self) -> Option<&ItemStack> {
        self.inventory
            .item_by_slot(EquipmentSlot::OffHand)
            .filter(|stack| !stack.is_empty())
    }
}

fn is_sign(state: calcite_data::BlockState) -> bool {
    matches!(state.block().use_item_rule(), UseItemRule::Sign | UseItemRule::CeilingHangingSign | UseItemRule::WallHangingSign)
}

fn placement_attempt(stack: &ItemStack) -> bool {
    let interaction = item_interaction(stack.item);
    interaction.block >= 0 || interaction.places_fluid || matches!(interaction.use_on, ItemUseOnRule::FlintAndSteel | ItemUseOnRule::FireCharge)
}
