use calcite_items::enchanting::{enchantment_cost, is_enchantable, select_enchantments};
use calcite_items::{ItemStack, registry_tag};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::super::PlayListener;
use super::super::Acting;
use crate::log;
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::cooking::item_id;
use crate::world::interaction::has_tag;

const LAPIS: &str = "minecraft:lapis_lazuli";
const BOOK: &str = "minecraft:book";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";
const IN_ENCHANTING_TABLE: &str = "minecraft:in_enchanting_table";
const POWER_PROVIDER: &str = "minecraft:enchantment_power_provider";
const POWER_TRANSMITTER: &str = "minecraft:enchantment_power_transmitter";
const CUSTOM: &str = "minecraft:custom";
const ENCHANT_ITEM: &str = "minecraft:enchant_item";
const USE_SOUND: &str = "minecraft:block.enchantment_table.use";
const OFFERS: usize = 3;
const NO_CLUE: i32 = -1;
const ITEM_SLOT: usize = 0;
const LAPIS_SLOT: usize = 1;
const INVENTORY_START: usize = 2;
const INVENTORY_END: usize = 38;
const SHELF_DISTANCE: i32 = 2;
const SHELF_HEIGHT: i32 = 1;
const PITCH_BASE: f32 = 0.9;
const PITCH_SPREAD: f32 = 0.1;

#[derive(Clone, Copy)]
pub(super) struct Offers {
    costs: [i32; OFFERS],
    seed: i32,
    enchantment_clues: [i32; OFFERS],
    level_clues: [i32; OFFERS],
}

impl Default for Offers {
    fn default() -> Offers {
        Offers {
            costs: [0; OFFERS],
            seed: 0,
            enchantment_clues: [NO_CLUE; OFFERS],
            level_clues: [NO_CLUE; OFFERS],
        }
    }
}

impl Offers {
    pub(super) fn opened(seed: i32) -> Offers {
        Offers { seed, ..Offers::default() }
    }

    pub(super) fn data(&self) -> Vec<i32> {
        let mut data = self.costs.to_vec();
        data.push(self.seed);
        data.extend(self.enchantment_clues);
        data.extend(self.level_clues);
        data
    }
}

pub(super) fn may_place(slot: usize, stack: &ItemStack) -> bool {
    slot == ITEM_SLOT || stack.item == item_id(LAPIS)
}

pub(super) fn moves(index: usize, clicked: &ItemStack) -> (usize, usize, bool) {
    match index {
        ITEM_SLOT | LAPIS_SLOT => (INVENTORY_START, INVENTORY_END, true),
        _ if clicked.item == item_id(LAPIS) => (LAPIS_SLOT, LAPIS_SLOT + 1, true),
        _ => (ITEM_SLOT, ITEM_SLOT + 1, false),
    }
}

fn is_plain_book(stack: &ItemStack) -> bool {
    stack.item == item_id(BOOK)
}

fn bookshelf_offsets() -> impl Iterator<Item = [i32; 3]> {
    (-SHELF_DISTANCE..=SHELF_DISTANCE)
        .flat_map(|z| (0..=SHELF_HEIGHT).flat_map(move |y| (-SHELF_DISTANCE..=SHELF_DISTANCE).map(move |x| [x, y, z])))
        .filter(|[x, _, z]| x.abs() == SHELF_DISTANCE || z.abs() == SHELF_DISTANCE)
}

fn valid_bookshelf(level: &Level, [x, y, z]: Pos, [dx, dy, dz]: [i32; 3]) -> bool {
    has_tag(level.block([x + dx, y + dy, z + dz]), POWER_PROVIDER)
        && has_tag(level.block([x + dx / 2, y + dy, z + dz / 2]), POWER_TRANSMITTER)
}

fn bookshelves(level: &Level, pos: Pos) -> i32 {
    bookshelf_offsets().filter(|&offset| valid_bookshelf(level, pos, offset)).count() as i32
}

fn enchantment_list(random: &mut LegacyRandom, seed: i32, stack: &ItemStack, slot: i32, cost: i32) -> Vec<(u32, i32)> {
    random.set_seed(i64::from(seed.wrapping_add(slot)));
    let Some(table) = registry_tag(ENCHANTMENT_REGISTRY, IN_ENCHANTING_TABLE) else {
        return Vec::new();
    };
    let mut list = select_enchantments(random, stack, cost, &table);
    if is_plain_book(stack) && list.len() > 1 {
        list.remove(random.next_int_bounded(list.len() as i32) as usize);
    }
    list
}

fn offers_for(level: &Level, pos: Pos, stack: &ItemStack, seed: i32) -> Offers {
    let mut offers = Offers::opened(seed);
    let bookcases = bookshelves(level, pos);
    let mut random = LegacyRandom::new(i64::from(seed));
    for (slot, cost) in offers.costs.iter_mut().enumerate() {
        *cost = enchantment_cost(&mut random, slot as i32, bookcases, stack);
        if *cost < slot as i32 + 1 {
            *cost = 0;
        }
    }
    for slot in 0..OFFERS {
        let cost = offers.costs[slot];
        if cost <= 0 {
            continue;
        }
        let list = enchantment_list(&mut random, seed, stack, slot as i32, cost);
        if !list.is_empty() {
            let (enchantment, level) = list[random.next_int_bounded(list.len() as i32) as usize];
            offers.enchantment_clues[slot] = enchantment as i32;
            offers.level_clues[slot] = level;
        }
    }
    offers
}

impl PlayListener {
    pub(super) fn enchanting_changed(&mut self, acting: &mut Acting) {
        let Some((pos, _)) = self.station() else {
            return;
        };
        let seed = self.state().offers.seed;
        match self.input(ITEM_SLOT).filter(|stack| is_enchantable(stack)) {
            Some(stack) => {
                let offers = offers_for(acting.world_level(), pos, stack, seed);
                self.state().offers = offers;
                self.broadcast_open_menu(acting);
            }
            None => self.state().offers = Offers::opened(seed),
        }
    }

    fn enchant_offer(&mut self, button: i32) -> Option<crate::game::plugins::smp_events::EnchantOffer> {
        let Some((pos, _)) = self.station() else {
            return None;
        };
        let Some(offer) = usize::try_from(button).ok().filter(|&offer| offer < OFFERS) else {
            log::error(&format!("{} pressed invalid button id: {button}", self.profile.name));
            return None;
        };
        let cost = self.state().offers.costs[offer];
        let levels = button + 1;
        let infinite = self.has_infinite_materials();
        let lapis = self.input(LAPIS_SLOT).map_or(0, |stack| stack.count);
        if lapis < levels && !infinite {
            return None;
        }
        let experience = self.vitals.experience_level();
        let Some(item) = self.input(ITEM_SLOT).cloned() else {
            return None;
        };
        if cost <= 0 || (experience < levels || experience < cost) && !infinite {
            return None;
        }
        let seed = self.state().offers.seed;
        let chosen = enchantment_list(&mut LegacyRandom::new(0), seed, &item, button, cost);
        let offers = self.state().offers;
        Some(crate::game::plugins::smp_events::EnchantOffer {
            pos, button, cost, item, chosen, clue: offers.enchantment_clues[offer], hint: offers.level_clues[offer],
        })
    }

    pub(in crate::game) fn menu_enchantment(&mut self, menu: i32, button: i32, shared: &mut crate::game::Shared) -> Option<(crate::game::plugins::smp_events::EnchantOffer, Vec<Option<ItemStack>>)> {
        if self.menus.active().id != menu || self.is_spectator() || !matches!(self.station(), Some((_, super::Station::Enchanting))) || !self.menu_still_valid(shared) { return None; }
        let offer = self.enchant_offer(button)?;
        if offer.chosen.is_empty() { return None; }
        Some((offer, self.menus.active().contents.craft.clone()))
    }

    pub(in crate::game) fn approve_enchantment(&mut self, menu: i32, offer: crate::game::plugins::smp_events::EnchantOffer, before: &[Option<ItemStack>]) -> bool {
        if self.menus.active().id != menu || self.menus.active().contents.craft != before || !matches!(self.station(), Some((_, super::Station::Enchanting))) { return false; }
        if offer.chosen.is_empty() || (!self.has_infinite_materials() && self.experience_level() < offer.cost) { return false; }
        self.state().approved = Some(Box::new(offer));
        true
    }

    pub(super) fn enchant(&mut self, button: i32, acting: &mut Acting) -> bool {
        let approved = self.state().approved.take().filter(|o| o.button == button);
        let Some(offer) = approved.map(|o| *o).or_else(|| self.enchant_offer(button)) else { return false };
        let crate::game::plugins::smp_events::EnchantOffer { pos, item, chosen, .. } = offer;
        let levels = button + 1;
        let infinite = self.has_infinite_materials();
        if chosen.is_empty() {
            return true;
        }
        self.give_experience_levels(-levels);
        let next_seed = self.random().next_int();
        self.carried.set_xp_seed(next_seed);
        let mut item = item;
        if is_plain_book(&item) {
            item = item.transmute_copy(item_id(ENCHANTED_BOOK), item.count);
            self.set_input(ITEM_SLOT, Some(item.clone()), acting);
        }
        for (enchantment, level) in chosen {
            item.enchant(enchantment, level);
        }
        self.menus.active_mut().contents.craft[ITEM_SLOT] = Some(item.clone());
        self.spend_lapis(levels, infinite, acting);
        self.award_named_stat(CUSTOM, ENCHANT_ITEM, 1, acting.commands, acting.scores);
        self.trigger_enchanted_item(&item, levels, acting);
        self.station_changed(acting);
        self.state().offers.seed = next_seed;
        self.station_changed(acting);
        let pitch = acting.world_level_mut().random.next_float() * PITCH_SPREAD + PITCH_BASE;
        self.play_at_station(pos, USE_SOUND, pitch, acting);
        true
    }

    fn spend_lapis(&mut self, levels: i32, infinite: bool, acting: &mut Acting) {
        let lapis = &mut self.menus.active_mut().contents.craft[LAPIS_SLOT];
        if let Some(stack) = lapis.as_mut()
            && !infinite
        {
            stack.count -= levels;
        }
        if lapis.as_ref().is_none_or(ItemStack::is_empty) {
            self.set_input(LAPIS_SLOT, None, acting);
        }
    }

    fn trigger_enchanted_item(&mut self, enchanted: &ItemStack, cost: i32, acting: &mut Acting) {
        let board = &*acting.scores.board;
        let mut announcements = Vec::new();
        let (advancements, mut rewards) = self.rewards(acting.commands, acting.shared, board, &mut announcements);
        advancements.enchanted_item(enchanted, cost, &mut rewards);
        acting.others.extend(announcements);
    }
}
