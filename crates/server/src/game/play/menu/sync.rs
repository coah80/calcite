use crate::outbox::Outbox;
use calcite_items::ItemStack;
use calcite_protocol::play::{self, HashedItem};


use super::super::PlayListener;
use super::super::advancements::{Broadcast, InventoryContents};
use super::layout::Place;
use super::{Acting, Holders, Menu, Remote, STATE_MASK, data, detached, encoded, gone, matches, shown};
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send};

struct SlotChange {
    trigger: Option<ItemStack>,
    packet: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
enum Which {
    Active,
    Inventory,
}

pub(super) fn next_state(state_id: &mut i32) -> i32 {
    *state_id = (*state_id + 1) & STATE_MASK;
    *state_id
}

impl Menu {
    fn trigger(&mut self, holders: &Holders, index: usize) -> Option<ItemStack> {
        if gone(self.kind, &self.owners, holders, index) {
            return None;
        }
        let current = shown(self.kind, &self.contents, &self.owners, holders, index);
        if matches(self.last[index].as_ref(), current) {
            return None;
        }
        self.last[index] = current.cloned();
        matches!(self.kind.slot(index).0, Place::Inventory(_)).then(|| current.cloned().unwrap_or_else(ItemStack::empty))
    }

    fn changes(&mut self, holders: &Holders, changes: &mut Vec<SlotChange>) -> Result<(), String> {
        for index in 0..self.slot_count() {
            if gone(self.kind, &self.owners, holders, index) {
                continue;
            }
            let trigger = self.trigger(holders, index);
            let current = shown(self.kind, &self.contents, &self.owners, holders, index);
            let matched = match self.suppressed {
                true => true,
                false => match self.remote[index].matches(current) {
                    Ok(matched) => matched,
                    Err(thrown) => {
                        changes.extend(trigger.map(|trigger| SlotChange { trigger: Some(trigger), packet: None }));
                        return Err(thrown);
                    }
                },
            };
            let mut packet = None;
            if !matched {
                self.remote[index] = Remote::Stack(current.cloned());
                let state = next_state(&mut self.state_id);
                packet = Some(play::container_set_slot(self.id, state, index as i16, &encoded(current)));
            }
            if trigger.is_some() || packet.is_some() {
                changes.push(SlotChange { trigger, packet });
            }
        }
        if self.suppressed {
            return Ok(());
        }
        let carried = self.contents.carried.as_ref();
        if !self.remote_carried.matches(carried)? {
            self.remote_carried = Remote::Stack(carried.cloned());
            changes.push(SlotChange {
                trigger: None,
                packet: Some(play::set_cursor_item(&encoded(carried))),
            });
        }
        if detached(holders.level, &self.owners) {
            return Ok(());
        }
        for (index, value) in data(self.kind, &self.contents, holders).into_iter().enumerate() {
            if self.remote_data[index] != value {
                self.remote_data[index] = value;
                changes.push(SlotChange {
                    trigger: None,
                    packet: Some(play::container_set_data(self.id, index as i16, value as i16)),
                });
            }
        }
        Ok(())
    }

    fn full_changes(&mut self, holders: &Holders) -> Vec<SlotChange> {
        let mut changes: Vec<SlotChange> = (0..self.slot_count())
            .filter_map(|index| self.trigger(holders, index))
            .map(|trigger| SlotChange {
                trigger: Some(trigger),
                packet: None,
            })
            .collect();
        changes.extend(self.content_packets(holders).into_iter().map(|packet| SlotChange {
            trigger: None,
            packet: Some(packet),
        }));
        changes
    }

    pub(super) fn content_packets(&mut self, holders: &Holders) -> Vec<Vec<u8>> {
        let mut packets = vec![self.content_packet(holders)];
        let current = data(self.kind, &self.contents, holders);
        if current.len() == self.remote_data.len() {
            self.remote_data = current;
        }
        for (index, value) in self.remote_data.iter().enumerate() {
            packets.push(play::container_set_data(self.id, index as i16, *value as i16));
        }
        packets
    }

    fn content_packet(&mut self, holders: &Holders) -> Vec<u8> {
        let mut slots = Vec::new();
        for index in 0..self.slot_count() {
            let current = if gone(self.kind, &self.owners, holders, index) {
                self.last[index].as_ref()
            } else {
                shown(self.kind, &self.contents, &self.owners, holders, index)
            };
            ItemStack::write_optional(current, &mut slots);
            self.remote[index] = Remote::Stack(current.cloned());
        }
        let carried = self.contents.carried.as_ref();
        self.remote_carried = Remote::Stack(carried.cloned());
        let state = next_state(&mut self.state_id);
        play::container_set_content(self.id, state, self.slot_count(), &slots, &encoded(carried))
    }

    pub(super) fn force_remote(&mut self, index: usize, stack: Option<&ItemStack>) {
        self.remote[index] = Remote::Stack(stack.cloned());
    }

    fn receive(&mut self, changed: &[(i16, Option<HashedItem>)], carried: &Option<HashedItem>) {
        for (slot, hashed) in changed {
            if let Some(remote) = usize::try_from(*slot).ok().and_then(|slot| self.remote.get_mut(slot)) {
                *remote = Remote::Hashed(hashed.clone());
            }
        }
        self.remote_carried = Remote::Hashed(carried.clone());
    }
}

impl PlayListener {
    pub fn broadcast_inventory(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        let _left_for_the_tick = self.broadcast(Which::Active, false, commands, shared, board, announcements);
    }

    pub fn broadcast_inventory_or_throw(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) -> Result<(), String> {
        self.broadcast(Which::Active, false, commands, shared, board, announcements)
    }

    pub(in crate::game::play) fn send_all_inventory_data(&mut self, commands: &Outbox, shared: &Shared) {
        for packet in self.all_inventory_data(shared) {
            send(commands, packet);
        }
    }

    pub(in crate::game::play) fn all_inventory_data(&mut self, shared: &Shared) -> Vec<Vec<u8>> {
        let holders = Holders {
            inventory: &self.inventory,
            ender: self.carried.ender_items(),
            level: &shared.world.levels[self.level],
        };
        self.menus.inventory.content_packets(&holders)
    }

    pub(super) fn broadcast_full_menu(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        let _hashes_unread = self.broadcast(Which::Active, true, commands, shared, board, announcements);
    }

    pub(super) fn broadcast_open_menu(&mut self, acting: &mut Acting) {
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        if self.menus.active().suppressed {
            let holders = Holders {
                inventory: &self.inventory,
                ender: self.carried.ender_items(),
                level: &acting.shared.world.levels[self.level],
            };
            let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
            let changes: Vec<SlotChange> = (0..menu.slot_count())
                .filter_map(|index| menu.trigger(&holders, index))
                .map(|trigger| SlotChange {
                    trigger: Some(trigger),
                    packet: None,
                })
                .collect();
            self.apply_changes(changes, acting.commands, acting.shared, board, &mut announcements);
        } else {
            let _left_for_the_tick = self.broadcast(Which::Active, false, acting.commands, acting.shared, board, &mut announcements);
        }
        acting.others.extend(announcements);
    }

    pub(super) fn broadcast_inventory_menu(&mut self, acting: &mut Acting) {
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        let _left_for_the_tick = self.broadcast(Which::Inventory, false, acting.commands, acting.shared, board, &mut announcements);
        acting.others.extend(announcements);
    }

    fn broadcast(
        &mut self,
        which: Which,
        full: bool,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) -> Result<(), String> {
        let holders = Holders {
            inventory: &self.inventory,
            ender: self.carried.ender_items(),
            level: &shared.world.levels[self.level],
        };
        let menu = match which {
            Which::Active => self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory),
            Which::Inventory => &mut self.menus.inventory,
        };
        menu.refresh_crafter(&holders);
        let mut changes = Vec::new();
        let thrown = match full {
            true => {
                changes = menu.full_changes(&holders);
                Ok(())
            }
            false => menu.changes(&holders, &mut changes),
        };
        self.apply_changes(changes, commands, shared, board, announcements);
        thrown
    }

    pub fn inventory_content_packet(&mut self, shared: &Shared) -> Vec<u8> {
        let holders = Holders {
            inventory: &self.inventory,
            ender: self.carried.ender_items(),
            level: &shared.world.levels[self.level],
        };
        self.menus.inventory.content_packet(&holders)
    }

    pub(super) fn active_content_packets(&mut self, acting: &Acting) -> Vec<Vec<u8>> {
        let holders = Holders {
            inventory: &self.inventory,
            ender: self.carried.ender_items(),
            level: acting.world_level(),
        };
        let menu = self.menus.open.as_mut().unwrap_or(&mut self.menus.inventory);
        menu.refresh_crafter(&holders);
        menu.content_packets(&holders)
    }

    pub(super) fn receive_remote(&mut self, changed: &[(i16, Option<HashedItem>)], carried: &Option<HashedItem>) {
        self.menus.active_mut().receive(changed, carried);
    }

    fn apply_changes(
        &mut self,
        changes: Vec<SlotChange>,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        if changes.is_empty() {
            return;
        }
        let stacks = self.inventory.container_stacks();
        let inventory = InventoryContents { stacks: &stacks, size: self.inventory.container_size() };
        let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
        for change in changes {
            if let Some(changed) = change.trigger {
                advancements.inventory_changed(&inventory, &changed, &mut rewards);
            }
            if let Some(packet) = change.packet {
                send(commands, packet);
            }
        }
    }
}
