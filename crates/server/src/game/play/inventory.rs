use calcite_items::{EquipmentSlot, ItemStack};
use calcite_world::SavedPlayer;

const MAIN_SLOTS: usize = 36;
const PREVENT_EQUIPMENT_DROP: &str = "minecraft:prevent_equipment_drop";
const OFFHAND_SLOT: usize = 40;
const CONTAINER_MAX_STACK_SIZE: i32 = 99;
const HOTBAR_SLOTS: usize = 9;
const EQUIPMENT_SLOTS: usize = 8;
const CONTAINER_EQUIPMENT: [EquipmentSlot; 7] = [
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
    EquipmentSlot::OffHand,
    EquipmentSlot::Body,
    EquipmentSlot::Saddle,
];

pub struct Inventory {
    main: Vec<Option<ItemStack>>,
    equipment: Vec<Option<ItemStack>>,
    selected: usize,
}

impl Inventory {
    pub fn load(saved: Option<&SavedPlayer>) -> Inventory {
        let mut inventory = Inventory {
            main: vec![None; MAIN_SLOTS],
            equipment: vec![None; EQUIPMENT_SLOTS],
            selected: saved
                .and_then(|saved| saved.selected_slot)
                .and_then(|slot| usize::try_from(slot).ok())
                .filter(|slot| *slot < HOTBAR_SLOTS)
                .unwrap_or(0),
        };
        if let Some(saved) = saved {
            for (slot, stack) in &saved.inventory {
                if let Some(target) = inventory.main.get_mut(usize::from(*slot)) {
                    *target = Some(stack.clone());
                }
            }
            for (slot, stack) in &saved.equipment {
                inventory.equipment[*slot as usize] = Some(stack.clone());
            }
        }
        inventory
    }

    pub fn selected_slot(&self) -> i32 {
        self.selected as i32
    }

    pub fn select(&mut self, slot: i16) -> bool {
        match usize::try_from(slot)
            .ok()
            .filter(|slot| *slot < HOTBAR_SLOTS)
        {
            Some(slot) => {
                self.selected = slot;
                true
            }
            None => false,
        }
    }

    pub fn item_by_slot(&self, slot: EquipmentSlot) -> Option<&ItemStack> {
        match slot {
            EquipmentSlot::MainHand => self.main[self.selected].as_ref(),
            other => self.equipment[other as usize].as_ref(),
        }
    }

    pub fn main_hand_mut(&mut self) -> Option<&mut ItemStack> {
        self.main[self.selected].as_mut()
    }

    pub fn set_item_by_slot(&mut self, slot: EquipmentSlot, stack: Option<ItemStack>) -> Option<ItemStack> {
        let stack = stack.filter(|stack| stack.count > 0);
        match slot {
            EquipmentSlot::MainHand => std::mem::replace(&mut self.main[self.selected], stack),
            other => std::mem::replace(&mut self.equipment[other as usize], stack),
        }
    }

    pub(super) fn death_items(&self)->impl Iterator<Item=&ItemStack>{
        self.main.iter().chain(EquipmentSlot::VALUES.into_iter().map(|slot|&self.equipment[slot as usize]))
            .filter_map(Option::as_ref)
            .filter(|stack|!stack.has_enchantment_effect(PREVENT_EQUIPMENT_DROP))
    }

    pub(super) fn take_death_drops(&mut self)->Vec<ItemStack>{
        let main=self.main.iter_mut().filter_map(Option::take);
        let worn=EquipmentSlot::VALUES.into_iter().filter_map(|slot|self.equipment[slot as usize].take());
        main.chain(worn).filter(|stack|!stack.has_enchantment_effect(PREVENT_EQUIPMENT_DROP)).collect()
    }

    pub(super) fn retain_death_items(&mut self,retained:&[calcite_plugins::Item]){
        let mut keep=retained.to_vec();
        for slot in self.main.iter_mut().chain(self.equipment.iter_mut()){
            if let Some(value)=slot.as_ref().and_then(calcite_plugins::Item::from_stack)
                &&let Some(i)=keep.iter().position(|item|*item==value){
                keep.remove(i);
            }else{*slot=None;}
        }
        for mut stack in keep.iter().filter_map(calcite_plugins::Item::stack){
            self.add(&mut stack,false);
        }
    }

    pub fn get(&self, slot: usize) -> Option<&ItemStack> {
        match slot {
            0..MAIN_SLOTS => self.main[slot].as_ref(),
            _ => self.equipment[CONTAINER_EQUIPMENT[slot - MAIN_SLOTS] as usize].as_ref(),
        }
    }

    pub(super) fn get_mut(&mut self, slot: usize) -> Option<&mut ItemStack> {
        match slot {
            0..MAIN_SLOTS => self.main[slot].as_mut(),
            _ => self.equipment[CONTAINER_EQUIPMENT[slot - MAIN_SLOTS] as usize].as_mut(),
        }
    }

    pub fn set(&mut self, slot: usize, stack: Option<ItemStack>) {
        let stack = stack.filter(|stack| stack.count > 0);
        match slot {
            0..MAIN_SLOTS => self.main[slot] = stack,
            _ => self.equipment[CONTAINER_EQUIPMENT[slot - MAIN_SLOTS] as usize] = stack,
        }
    }

    pub fn size(&self) -> usize {
        MAIN_SLOTS + CONTAINER_EQUIPMENT.len()
    }

    pub fn contains(&self, wanted: &ItemStack) -> bool {
        (0..MAIN_SLOTS + CONTAINER_EQUIPMENT.len())
            .filter_map(|slot| self.get(slot))
            .any(|stack| !stack.is_empty() && stack.same_item_same_components(wanted))
    }

    pub(super) fn pickup_remaining(&self, stack: &ItemStack) -> i32 {
        if stack.is_damaged() { return if self.free_slot().is_some() { 0 } else { stack.count }; }
        let mut remaining = stack.count;
        for slot in (0..MAIN_SLOTS).chain([OFFHAND_SLOT]) {
            match self.get(slot) {
                None if slot != OFFHAND_SLOT => remaining -= max_stack_size(stack),
                Some(current) if self.has_room_for(slot, stack) => remaining -= max_stack_size(current) - current.count,
                _ => {}
            }
            if remaining <= 0 { return 0; }
        }
        remaining
    }

    pub fn add(&mut self, stack: &mut ItemStack, infinite: bool) -> bool {
        if stack.count <= 0 {
            return false;
        }
        if stack.is_damaged() {
            return match self.free_slot() {
                Some(slot) => {
                    self.main[slot] = Some(stack.copy_with_count(stack.count));
                    stack.count = 0;
                    true
                }
                None if infinite => {
                    stack.count = 0;
                    true
                }
                None => false,
            };
        }
        let mut last;
        loop {
            last = stack.count;
            stack.count = self.add_resource(stack);
            if stack.count <= 0 || stack.count >= last {
                break;
            }
        }
        if stack.count == last && infinite {
            stack.count = 0;
            return true;
        }
        stack.count < last
    }

    pub fn place_back(&mut self, stack: &mut ItemStack, infinite: bool) -> Vec<usize> {
        let mut updated = Vec::new();
        while !stack.is_empty() {
            let Some(slot) = self.slot_with_room(stack).or_else(|| self.free_slot()) else {
                break;
            };
            let space = stack.max_stack_size() - self.get(slot).map_or(0, |existing| existing.count);
            let mut part = stack.split(space);
            if self.add_at(slot, &mut part, infinite) {
                updated.push(slot);
            }
        }
        updated
    }

    fn add_at(&mut self, slot: usize, stack: &mut ItemStack, infinite: bool) -> bool {
        if stack.is_empty() {
            return false;
        }
        if stack.is_damaged() {
            self.main[slot] = Some(stack.copy_with_count(stack.count));
            stack.count = 0;
            return true;
        }
        let mut last;
        loop {
            last = stack.count;
            stack.count = self.add_resource_at(slot, stack);
            if stack.count <= 0 || stack.count >= last {
                break;
            }
        }
        if stack.count == last && infinite {
            stack.count = 0;
            return true;
        }
        stack.count < last
    }

    fn free_slot(&self) -> Option<usize> {
        self.main.iter().position(Option::is_none)
    }

    fn has_room_for(&self, slot: usize, stack: &ItemStack) -> bool {
        self.get(slot).is_some_and(|existing| {
            existing.same_item_same_components(stack)
                && existing.is_stackable()
                && existing.count < max_stack_size(existing)
        })
    }

    pub fn find_crafting_ingredient(&self, item: u32, existing: Option<&ItemStack>) -> Option<usize> {
        (0..MAIN_SLOTS).find(|&slot| {
            self.main[slot].as_ref().is_some_and(|stack| {
                stack.item == item
                    && usable_for_crafting(stack)
                    && existing.is_none_or(|existing| existing.same_item_same_components(stack))
            })
        })
    }

    pub(super) fn slot_with_room(&self, stack: &ItemStack) -> Option<usize> {
        if self.has_room_for(self.selected, stack) {
            return Some(self.selected);
        }
        if self.has_room_for(OFFHAND_SLOT, stack) {
            return Some(OFFHAND_SLOT);
        }
        (0..MAIN_SLOTS).find(|slot| self.has_room_for(*slot, stack))
    }

    fn add_resource(&mut self, stack: &ItemStack) -> i32 {
        match self.slot_with_room(stack).or_else(|| self.free_slot()) {
            Some(slot) => self.add_resource_at(slot, stack),
            None => stack.count,
        }
    }

    fn add_resource_at(&mut self, slot: usize, stack: &ItemStack) -> i32 {
        let existing = self.get(slot).map_or(0, |existing| existing.count);
        let room = max_stack_size(stack) - existing;
        let added = stack.count.min(room);
        if added <= 0 {
            return stack.count;
        }
        match self.get_mut(slot) {
            Some(existing) => existing.count += added,
            None => self.set(slot, Some(stack.copy_with_count(added))),
        }
        stack.count - added
    }

    pub fn clear_or_count(&mut self, test: impl Fn(&ItemStack) -> bool, counting: bool, amount: i32) -> i32 {
        let mut count: i32 = 0;
        for slot in 0..MAIN_SLOTS + CONTAINER_EQUIPMENT.len() {
            let removed = clear_or_count_stack(self.get_mut(slot), &test, counting, amount.wrapping_sub(count));
            if removed > 0 && !counting && self.get(slot).is_some_and(|stack| stack.count <= 0) {
                self.set(slot, None);
            }
            count = count.wrapping_add(removed);
        }
        count
    }

    pub fn container_stacks(&self) -> Vec<ItemStack> {
        self.main
            .iter()
            .chain(CONTAINER_EQUIPMENT.iter().map(|&slot| &self.equipment[slot as usize]))
            .flatten()
            .filter(|stack| !stack.is_empty())
            .cloned()
            .collect()
    }

    pub fn container_size(&self) -> usize {
        MAIN_SLOTS + CONTAINER_EQUIPMENT.len()
    }

    pub fn saved_items(&self) -> Vec<(u8, &ItemStack)> {
        self.main
            .iter()
            .enumerate()
            .filter_map(|(slot, stack)| Some((slot as u8, stack.as_ref()?)))
            .collect()
    }

    pub fn saved_equipment(&self) -> Vec<(EquipmentSlot, &ItemStack)> {
        EquipmentSlot::VALUES
            .into_iter()
            .filter(|slot| *slot != EquipmentSlot::MainHand)
            .filter_map(|slot| Some((slot, self.equipment[slot as usize].as_ref()?)))
            .collect()
    }
}

pub fn usable_for_crafting(stack: &ItemStack) -> bool {
    !stack.is_damaged() && !stack.is_enchanted() && !stack.has_custom_name()
}

pub fn clear_or_count_stack(
    stack: Option<&mut ItemStack>,
    test: impl Fn(&ItemStack) -> bool,
    counting: bool,
    limit: i32,
) -> i32 {
    let Some(stack) = stack.filter(|stack| !stack.is_empty() && test(stack)) else {
        return 0;
    };
    if counting {
        return stack.count;
    }
    let removed = if limit < 0 { stack.count } else { limit.min(stack.count) };
    stack.count -= removed;
    removed
}

fn max_stack_size(stack: &ItemStack) -> i32 {
    stack.max_stack_size().min(CONTAINER_MAX_STACK_SIZE)
}
