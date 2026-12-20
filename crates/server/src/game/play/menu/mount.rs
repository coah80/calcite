use crate::outbox::Outbox;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::Sound;
use calcite_random::RandomSource;

use super::super::{PlayListener, equip_sound_on};
use super::super::advancements::Broadcast;
use super::layout::{Kind, gear_index};
use super::{Acting, GearChange, present};

use super::super::chatting::Followup;
use super::super::scores::Scores;
use crate::game::{Shared, send};
use crate::game::sounds::PlacedSound;
use crate::world::containers::MountFacts;

const GEAR_SLOTS: usize = 2;
const MAIN_SLOTS: usize = 27;
const HOTBAR_SLOTS: usize = 9;
const STILL_VALID_BUFFER: f64 = 4.0;
const EQUIP_VOLUME: f32 = 1.0;
const EQUIP_PITCH: f32 = 1.0;

pub struct MountScreen {
    pub id: i32,
    pub columns: usize,
    pub inventory: u32,
    pub title: calcite_nbt::Tag,
}

fn same(old: Option<&ItemStack>, new: Option<&ItemStack>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) => old.same_item_same_components(new),
        (old, new) => old.is_none() && new.is_none(),
    }
}

impl PlayListener {
    pub fn open_mount(&mut self, screen: &MountScreen, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.open_mount_menu(screen, &mut acting);
        acting.finish(followups);
    }

    pub fn open_mount_id(&self) -> Option<i32> {
        match self.menus.open_kind() {
            Some(Kind::Mount { id, .. }) => Some(id),
            _ => None,
        }
    }

    fn open_mount_menu(&mut self, screen: &MountScreen, acting: &mut Acting) {
        let kind = Kind::Mount { id: screen.id, columns: screen.columns, inventory: screen.inventory };
        self.open_menu(kind, &screen.title, None, acting);
    }

    pub(super) fn mount_still_valid(&self, shared: &Shared, id: i32, inventory: u32) -> bool {
        let eye = self.eye_position(shared, true);
        shared.world.levels[self.level].entity_chest(id).is_some_and(|chest| {
            let unchanged = chest.mount.is_some_and(|mount| mount.inventory == inventory);
            unchanged && !chest.removed && self.within_interaction_range(&chest.bounds, eye, STILL_VALID_BUFFER)
        })
    }

    fn mount_facts(&self, acting: &Acting) -> Option<(i32, MountFacts)> {
        let Some(Kind::Mount { id, .. }) = self.menus.open_kind() else {
            return None;
        };
        Some((id, acting.world_level().entity_chest(id)?.mount?))
    }

    pub(super) fn gear_may_place(&self, slot: EquipmentSlot, stack: &ItemStack, acting: &Acting) -> bool {
        let Some((_, mount)) = self.mount_facts(acting) else {
            return false;
        };
        let usable = match slot {
            EquipmentSlot::Saddle => mount.saddle_usable,
            EquipmentSlot::Body => mount.body_usable,
            _ => true,
        };
        stack.equippable().is_some_and(|equippable| equippable.slot == slot && usable && equippable.can_be_equipped_by(mount.kind))
    }

    pub(super) fn on_equip_gear(&mut self, slot: EquipmentSlot, old: Option<&ItemStack>, new: Option<&ItemStack>, acting: &mut Acting) {
        let Some((id, mount)) = self.mount_facts(acting) else {
            return;
        };
        if same(old, new) || mount.first_tick {
            return;
        }
        let equippable = new.and_then(ItemStack::equippable);
        let equipped = equippable.is_some();
        let sounded = !mount.silent && equippable.as_ref().is_some_and(|equippable| equippable.slot == slot);
        if let Some(item_sound) = equippable.filter(|_| sounded).and_then(|equippable| equippable.sound) {
            let position = acting.world_level().entity_chest(id).map_or([0.0; 3], |chest| chest.position);
            let seed = acting.world_level().sound_seeds.borrow_mut().next_long();
            let sound = Sound { source: mount.source, position, volume: EQUIP_VOLUME, pitch: EQUIP_PITCH, seed };
            let (packet, range) = equip_sound_on(slot, item_sound, Some(mount.saddle_sound)).packet(&sound);
            let placed = PlacedSound { range, level: self.level_index(), position, volume: EQUIP_VOLUME, packet };
            send(acting.commands, placed.packet.clone());
            acting.others.push(Broadcast::Sound(placed));
        }
        acting.gear.push(GearChange::Equipped { id, sounded, equipped });
    }

    pub(super) fn put_gear(&mut self, id: i32, slot: EquipmentSlot, stack: Option<ItemStack>, acting: &mut Acting) {
        let stack = present(stack);
        let Some(target) = acting.world_level_mut().entity_chest_mut(id).and_then(|chest| chest.items.get_mut(gear_index(slot))) else {
            return;
        };
        let old = std::mem::replace(target, stack.clone()).filter(|old| !old.is_empty());
        self.on_equip_gear(slot, old.as_ref(), stack.as_ref(), acting);
        acting.gear.push(GearChange::Set { id, slot, stack });
    }

    pub(super) fn quick_move_mount(&mut self, index: usize, acting: &mut Acting) -> Option<ItemStack> {
        let clicked = self.menu_item(acting, index)?.clone();
        let mut stack = clicked.clone();
        let kind = self.menus.active().kind;
        let chest = kind.container_size() - GEAR_SLOTS;
        let player_start = GEAR_SLOTS + chest;
        if index < player_start {
            if !self.move_item_stack_to(&mut stack, player_start, kind.slot_count(), true, acting) {
                return None;
            }
        } else if let Some(gear) = self.empty_gear_for(&stack, acting) {
            if !self.move_item_stack_to(&mut stack, gear, gear + 1, false, acting) {
                return None;
            }
        } else if chest == 0 || !self.move_item_stack_to(&mut stack, GEAR_SLOTS, player_start, false, acting) {
            self.shuffle_player_slots(index, player_start, &mut stack, acting);
            self.shrink_in_place(index, &stack, acting);
            return None;
        }
        if stack.is_empty() {
            self.set_by_player_from(index, None, None, acting);
        } else if let Some(source) = self.menu_item_mut(acting, index) {
            source.count = stack.count;
            self.slot_changed(index, acting);
        }
        Some(clicked)
    }

    fn empty_gear_for(&self, stack: &ItemStack, acting: &Acting) -> Option<usize> {
        [1, 0].into_iter().find(|&gear| self.may_place(gear, stack, acting) && self.menu_item(acting, gear).is_none())
    }

    fn shuffle_player_slots(&mut self, index: usize, player_start: usize, stack: &mut ItemStack, acting: &mut Acting) {
        let hotbar_start = player_start + MAIN_SLOTS;
        let hotbar_end = hotbar_start + HOTBAR_SLOTS;
        if (hotbar_start..hotbar_end).contains(&index) {
            self.move_item_stack_to(stack, player_start, hotbar_start, false, acting);
        } else if (player_start..hotbar_start).contains(&index) {
            self.move_item_stack_to(stack, hotbar_start, hotbar_end, false, acting);
        } else {
            self.move_item_stack_to(stack, hotbar_start, hotbar_start, false, acting);
        }
    }
}
