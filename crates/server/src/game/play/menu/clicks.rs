use calcite_items::ItemStack;
use calcite_protocol::play::{ClickInput, ContainerClick};

use super::super::{CREATIVE, PlayListener, SPECTATOR};
use super::layout::{Kind, Rule};
use super::{Acting, Outgoing, Station, present};
use crate::world::maps::post_process;

const OUTSIDE: i16 = -999;
const NO_SLOT: i16 = -1;
const OFFHAND_BUTTON: i8 = 40;
const HOTBAR_BUTTONS: i8 = 9;
const PRIMARY: i8 = 0;
const SECONDARY: i8 = 1;
const QUICK_CRAFT_START: i32 = 0;
const QUICK_CRAFT_CONTINUE: i32 = 1;
const QUICK_CRAFT_END: i32 = 2;
const QUICK_CRAFT_CLONE: i32 = 2;

pub struct Drag {
    pub menu: i32,
    pub single: bool,
    pub old: ItemStack,
    pub remaining: i32,
    pub slots: Vec<(usize, ItemStack)>,
}

fn click_thrown(thrown: &str) -> String {
    format!("net.minecraft.ReportedException: Container click\nCaused by: {thrown}")
}

impl PlayListener {
    pub(in super::super) fn container_click(&mut self, click: &ContainerClick, now: u64, acting: &mut Acting) {
        self.last_action = now;
        if click.container != self.menus.active().id {
            return;
        }
        if self.game_mode == SPECTATOR || self.entity_data.health() <= 0.0 {
            for packet in self.active_content_packets(acting) {
                crate::game::send(acting.commands, packet);
            }
            return;
        }
        if !self.menu_still_valid(acting.shared) {
            return;
        }
        let slot = click.slot;
        if !(slot == NO_SLOT || slot == OUTSIDE || (slot as i32) < self.menus.active().slot_count() as i32) {
            return;
        }
        let resync = click.state_id != self.menus.active().state_id;
        self.menus.active_mut().suppressed = true;
        if let Err(problem) = self.do_click(slot, click.button, click.input, acting) {
            self.fail_packet(&super::click_report::describe(click), &problem);
            return;
        }
        self.menus.active_mut().suppressed = false;
        if acting.pending_click() || acting.anvil.is_some() { return; }
        self.receive_remote(&click.changed, &click.carried);
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        if resync {
            self.broadcast_full_menu(acting.commands, acting.shared, board, &mut announcements);
        } else if let Err(thrown) = self.broadcast_inventory_or_throw(acting.commands, acting.shared, board, &mut announcements) {
            self.fail_packet(&super::click_report::describe(click), &thrown);
        }
        acting.others.extend(announcements);
    }

    pub(super) fn button_click(&mut self, container: i32, button: i32, now: u64, acting: &mut Acting) {
        self.last_action = now;
        if self.game_mode == SPECTATOR || container != self.menus.active().id || !self.menu_still_valid(acting.shared) {
            return;
        }
        if self.station_button(button, acting) || self.lectern_button(button, acting) {
            self.broadcast_open_menu(acting);
        }
    }

    fn infinite_materials(&self) -> bool {
        self.game_mode == CREATIVE
    }

    fn valid_index(&self, slot: i16) -> Option<usize> {
        usize::try_from(slot).ok().filter(|index| *index < self.menus.active().slot_count())
    }

    fn slot_error(&self, slot: i16) -> String {
        let count = self.menus.active().slot_count();
        click_thrown(&format!("java.lang.IndexOutOfBoundsException: Index {slot} out of bounds for length {count}"))
    }

    fn do_click(&mut self, slot: i16, button: i8, input: ClickInput, acting: &mut Acting) -> Result<(), String> {
        if input == ClickInput::QuickCraft {
            return self.quick_craft(slot, button, acting);
        }
        if self.menus.active().quick_craft.status != 0 {
            self.menus.active_mut().reset_quick_craft();
            return Ok(());
        }
        let index = self.valid_index(slot);
        match input {
            ClickInput::Pickup | ClickInput::QuickMove if button == PRIMARY || button == SECONDARY => {
                if slot == OUTSIDE {
                    self.drop_carried(button == PRIMARY, acting);
                    return Ok(());
                }
                let Some(index) = index else {
                    return Ok(());
                };
                if input == ClickInput::QuickMove {
                    self.quick_move_all(index, acting);
                } else {
                    self.pickup(index, button == PRIMARY, acting)?;
                }
            }
            ClickInput::Swap if (0..HOTBAR_BUTTONS).contains(&button) || button == OFFHAND_BUTTON => {
                let Some(index) = index else {
                    return Err(self.slot_error(slot));
                };
                self.swap(index, button as usize, acting);
            }
            ClickInput::Clone if self.infinite_materials() && self.menus.carried().is_none() => {
                if let Some(index) = index
                    && let Some(stack) = self.menu_item(acting, index)
                {
                    let mut clone = stack.copy_with_count(stack.max_stack_size());
                    if matches!(self.rule(index), Rule::Result | Rule::Product(Station::Cartography)) {
                        post_process(&mut clone, &mut acting.shared.world.maps.lock());
                    }
                    self.menus.set_carried(Some(clone));
                }
            }
            ClickInput::Throw if self.menus.carried().is_none() => {
                if let Some(index) = index {
                    self.throw_from_slot(index, button, acting);
                }
            }
            ClickInput::PickupAll => {
                if let Some(index) = index {
                    self.pickup_all(index, button == PRIMARY, acting);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn quick_move_all(&mut self, index: usize, acting: &mut Acting) {
        if !self.may_pickup(acting, index) {
            return;
        }
        let mut clicked = self.quick_move_stack(index, acting);
        while let Some(moved) = &clicked
            && self.menu_item(acting, index).is_some_and(|stack| stack.item == moved.item)
        {
            clicked = self.quick_move_stack(index, acting);
        }
    }

    fn pickup(&mut self, index: usize, primary: bool, acting: &mut Acting) -> Result<(), String> {
        if self.bundle_click(index, primary, acting).map_err(click_thrown)? {
            self.slot_changed(index, acting);
            return Ok(());
        }
        let clicked = self.menu_item(acting, index).cloned();
        let carried = self.menus.carried().cloned();
        match (clicked, carried) {
            (None, None) => {}
            (None, Some(carried)) => {
                let amount = if primary { carried.count } else { 1 };
                let left = self.safe_insert(index, carried, amount, acting);
                self.menus.set_carried(left);
            }
            (Some(clicked), carried) if self.may_pickup(acting, index) => match carried {
                None => {
                    let amount = if primary { clicked.count } else { (clicked.count + 1) / 2 };
                    if let Some(mut taken) = self.try_remove(index, amount, i32::MAX, acting) {
                        self.on_take(index, &mut taken, acting);
                        self.menus.set_carried(Some(taken));
                    }
                }
                Some(carried) if self.may_place(index, &carried, acting) => {
                    if clicked.same_item_same_components(&carried) {
                        let amount = if primary { carried.count } else { 1 };
                        let left = self.safe_insert(index, carried, amount, acting);
                        self.menus.set_carried(left);
                    } else if carried.count <= self.slot_max_stack_size(index, &carried) {
                        self.menus.set_carried(Some(clicked));
                        self.set_by_player(index, Some(carried), acting);
                    }
                }
                Some(carried) if clicked.same_item_same_components(&carried) => {
                    let room = carried.max_stack_size() - carried.count;
                    if let Some(mut taken) = self.try_remove(index, clicked.count, room, acting) {
                        let grown = carried.copy_with_count(carried.count + taken.count);
                        self.menus.set_carried(Some(grown));
                        self.on_take(index, &mut taken, acting);
                    }
                }
                Some(_) => {}
            },
            _ => {}
        }
        self.slot_changed(index, acting);
        Ok(())
    }

    fn swap(&mut self, index: usize, button: usize, acting: &mut Acting) {
        if self.inventory.get(button).is_none() && self.may_pickup(acting, index) {
            self.before_product_take(index, acting);
        }
        let source = self.inventory.get(button).cloned();
        let target = self.menu_item(acting, index).cloned();
        match (source, target) {
            (None, None) => {}
            (None, Some(mut target)) => {
                if self.may_pickup(acting, index) {
                    self.inventory.set(button, Some(target.clone()));
                    self.on_swap_craft(index, target.count);
                    self.set_by_player(index, None, acting);
                    self.on_take(index, &mut target, acting);
                    self.inventory.set(button, Some(target));
                }
            }
            (Some(mut source), None) => {
                if self.may_place(index, &source, acting) {
                    let max = self.slot_max_stack_size(index, &source);
                    if source.count > max {
                        let part = source.split(max);
                        self.inventory.set(button, present(Some(source)));
                        self.set_by_player(index, Some(part), acting);
                    } else {
                        self.inventory.set(button, None);
                        self.set_by_player(index, Some(source), acting);
                    }
                }
            }
            (Some(mut source), Some(mut target)) => {
                if self.may_pickup(acting, index) && self.may_place(index, &source, acting) {
                    let max = self.slot_max_stack_size(index, &source);
                    if source.count > max {
                        let part = source.split(max);
                        self.inventory.set(button, present(Some(source)));
                        self.set_by_player(index, Some(part), acting);
                        self.on_take(index, &mut target, acting);
                        let infinite = self.infinite_materials();
                        if !self.inventory.add(&mut target, infinite) {
                            self.drop_overflow(target, acting);
                        }
                    } else {
                        self.inventory.set(button, Some(target.clone()));
                        self.set_by_player(index, Some(source), acting);
                        self.on_take(index, &mut target, acting);
                        self.inventory.set(button, Some(target));
                    }
                }
            }
        }
    }

    fn pickup_all(&mut self, index: usize, forward: bool, acting: &mut Acting) {
        let Some(mut carried) = self.menus.carried().cloned() else {
            return;
        };
        if self.menu_item(acting, index).is_some() && self.may_pickup(acting, index) || matches!(self.menus.active().kind, Kind::Merchant(_)) {
            return;
        }
        let count = self.menus.active().slot_count();
        let order: Vec<usize> = if forward { (0..count).collect() } else { (0..count).rev().collect() };
        for pass in 0..2 {
            for &target in &order {
                if carried.count >= carried.max_stack_size() {
                    break;
                }
                let Some(stack) = self.menu_item(acting, target) else {
                    continue;
                };
                let excluded = match self.rule(target) {
                    _ if matches!(self.menus.active().kind, Kind::Merchant(_)) => true,
                    Rule::Result => self.menus.active().kind.crafts(),
                    Rule::Product(station) => station.excluded_from_pickup_all(),
                    _ => false,
                };
                if !can_quick_replace(Some(stack), &carried, true) || !self.may_pickup(acting, target) || excluded {
                    continue;
                }
                if pass == 0 && stack.count == stack.max_stack_size() {
                    continue;
                }
                let count = stack.count;
                let room = carried.max_stack_size() - carried.count;
                let taken = self.safe_take(target, count, room, acting);
                carried.count += taken.map_or(0, |taken| taken.count);
                self.menus.set_carried(Some(carried.clone()));
            }
        }
    }

    fn quick_craft(&mut self, slot: i16, button: i8, acting: &mut Acting) -> Result<(), String> {
        let mask = i32::from(button);
        let menu = self.menus.active_mut();
        let expected = menu.quick_craft.status;
        let status = mask & 3;
        menu.quick_craft.status = status;
        if (expected != QUICK_CRAFT_CONTINUE || status != QUICK_CRAFT_END) && expected != status {
            menu.reset_quick_craft();
            return Ok(());
        }
        let Some(carried) = self.menus.carried().cloned() else {
            self.menus.active_mut().reset_quick_craft();
            return Ok(());
        };
        match status {
            QUICK_CRAFT_START => {
                let kind = (mask >> 2) & 3;
                let infinite = self.infinite_materials();
                let menu = self.menus.active_mut();
                menu.quick_craft.kind = kind;
                if kind == 0 || kind == 1 || (kind == QUICK_CRAFT_CLONE && infinite) {
                    menu.quick_craft.status = QUICK_CRAFT_CONTINUE;
                    menu.quick_craft.slots.clear();
                } else {
                    menu.reset_quick_craft();
                }
            }
            QUICK_CRAFT_CONTINUE => {
                let Some(index) = self.valid_index(slot) else {
                    return Err(self.slot_error(slot));
                };
                let quick_craft = &self.menus.active().quick_craft;
                if can_quick_replace(self.menu_item(acting, index), &carried, true)
                    && self.may_place(index, &carried, acting)
                    && (quick_craft.kind == QUICK_CRAFT_CLONE || carried.count > quick_craft.slots.len() as i32)
                    && !quick_craft.slots.contains(&index)
                {
                    self.menus.active_mut().quick_craft.slots.push(index);
                }
            }
            QUICK_CRAFT_END => {
                let finished = self.finish_quick_craft(carried, acting);
                self.menus.active_mut().reset_quick_craft();
                finished?;
            }
            _ => self.menus.active_mut().reset_quick_craft(),
        }
        Ok(())
    }

    fn finish_quick_craft(&mut self, carried: ItemStack, acting: &mut Acting) -> Result<(), String> {
        let menu = self.menus.active_mut();
        let mut slots = std::mem::take(&mut menu.quick_craft.slots);
        let kind = menu.quick_craft.kind;
        if slots.is_empty() {
            return Ok(());
        }
        let watched = acting.shared.inventory_hooks.drag;
        if slots.len() == 1 && !watched {
            let slot = slots[0] as i16;
            self.menus.active_mut().reset_quick_craft();
            return self.do_click(slot, kind as i8, ClickInput::Pickup, acting);
        }
        slots.sort_unstable();
        let mut proposed = watched.then(|| Vec::with_capacity(slots.len()));
        let mut remaining = carried.count;
        for &index in &slots {
            if !can_quick_replace(self.menu_item(acting, index), &carried, true)
                || !self.may_place(index, &carried, acting)
                || !(kind == QUICK_CRAFT_CLONE || carried.count >= slots.len() as i32)
            {
                continue;
            }
            let existing = self.menu_item(acting, index).map_or(0, |stack| stack.count);
            let max = carried.max_stack_size().min(self.slot_max_stack_size(index, &carried));
            let placed = (place_count(slots.len(), kind, &carried) + existing).min(max);
            remaining -= placed - existing;
            let stack = carried.copy_with_count(placed);
            if let Some(proposed) = &mut proposed {
                proposed.push((index, stack));
            } else {
                self.set_by_player(index, Some(stack), acting);
            }
        }
        if let Some(slots) = proposed {
            acting.defer(Outgoing::Drag(Drag {
                menu: self.active_menu_id(),
                single: kind == 1,
                old: carried,
                remaining,
                slots,
            }));
        } else {
            self.menus.set_carried(Some(carried.copy_with_count(remaining)));
        }
        Ok(())
    }

    pub(in crate::game) fn apply_drag(&mut self, drag: Drag, change: calcite_plugins::Change<calcite_plugins::Item>, acting: &mut Acting) {
        use calcite_plugins::Change;
        if self.active_menu_id() != drag.menu { return; }
        let cursor = match change {
            Change::Cancel => None,
            Change::Keep => Some(present(Some(drag.old.copy_with_count(drag.remaining)))),
            Change::Replace(item) if item.is_empty() => Some(None),
            Change::Replace(item) => item.stack().map(Some),
        };
        if let Some(cursor) = cursor {
            for (index, stack) in drag.slots {
                self.set_by_player(index, Some(stack), acting);
            }
            self.menus.set_carried(cursor);
        } else {
            self.menus.set_carried(Some(drag.old));
        }
        if acting.anvil.is_none() {
            self.broadcast_full_menu(acting.commands, acting.shared, acting.scores.board, &mut acting.others);
        }
    }
}

fn can_quick_replace(slot: Option<&ItemStack>, stack: &ItemStack, ignore_size: bool) -> bool {
    match slot {
        None => true,
        Some(existing) if existing.same_item_same_components(stack) => {
            existing.count + if ignore_size { 0 } else { stack.count } <= stack.max_stack_size()
        }
        Some(_) => false,
    }
}

fn place_count(slots: usize, kind: i32, stack: &ItemStack) -> i32 {
    match kind {
        0 => (stack.count as f32 / slots as f32).floor() as i32,
        1 => 1,
        QUICK_CRAFT_CLONE => stack.max_stack_size(),
        _ => stack.count,
    }
}
