use super::super::{CREATIVE, PlayListener};
use super::layout::Kind;
use super::{Acting, Holders};
use crate::world::blocks::Pos;

const PREVIOUS_PAGE: i32 = 1;
const NEXT_PAGE: i32 = 2;
const TAKE_BOOK: i32 = 3;
const PAGE_JUMP_START: i32 = 100;

pub(super) fn lectern_data(holders: &Holders, pos: Pos) -> Vec<i32> {
    vec![holders.level.lectern(pos).map_or(0, |lectern| lectern.page)]
}

impl PlayListener {
    pub(in crate::game) fn lectern_take(&self, container: i32, button: i32, shared: &mut crate::game::Shared) -> Option<(Pos, calcite_items::ItemStack)> {
        let Kind::Lectern(pos) = self.menus.active().kind else { return None };
        if button != TAKE_BOOK || container != self.menus.active().id || self.is_spectator() || !self.abilities.may_build() || !self.menu_still_valid(shared) { return None; }
        Some((pos, shared.world.levels[self.level].lectern(pos)?.book.clone()?))
    }

    pub(super) fn lectern_button(&mut self, button: i32, acting: &mut Acting) -> bool {
        let Kind::Lectern(pos) = self.menus.active().kind else {
            return false;
        };
        let page = acting.world_level_mut().lectern(pos).map_or(0, |lectern| lectern.page);
        let target = match button {
            _ if button >= PAGE_JUMP_START => button - PAGE_JUMP_START,
            PREVIOUS_PAGE => page - 1,
            NEXT_PAGE => page + 1,
            TAKE_BOOK => return self.take_lectern_book(pos, acting),
            _ => return false,
        };
        acting.world_level_mut().set_lectern_page(pos, target);
        self.drain_menu_effects(acting);
        self.broadcast_open_menu(acting);
        true
    }

    fn take_lectern_book(&mut self, pos: Pos, acting: &mut Acting) -> bool {
        if !self.abilities.may_build() {
            return false;
        }
        let book = acting.world_level_mut().take_book(pos);
        self.drain_menu_effects(acting);
        if let Some(mut book) = book.filter(|book| !book.is_empty()) {
            let infinite = self.game_mode == CREATIVE;
            if !self.inventory.add(&mut book, infinite) {
                self.drop_stack(book, false, true, acting);
            }
        }
        true
    }

    pub(super) fn drain_menu_effects(&mut self, acting: &mut Acting) {
        let mut effects = Vec::new();
        acting.world_level_mut().drain_events(&mut effects);
        self.apply_effects(acting.commands, effects);
    }
}
