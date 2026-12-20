use calcite_items::Value;
use calcite_nbt::Tag;

use super::Game;
use super::play::item_use::{ResolvedBook, UnresolvedBook};
use super::commands::CommandSource;
use crate::world::blocks::Pos;
use crate::world::drops::center;
use super::component::{Decoding, decode, encode, json_length};
use crate::messages::ConnectionId;

const PAGE_LENGTH: usize = 32767;
const WRITTEN_BOOK_CONTENT: &str = "minecraft:written_book_content";

impl Game {
    pub(super) fn resolved_book(&self, id: ConnectionId, hand: i32) -> Option<ResolvedBook> {
        self.resolve_player_book(id, self.player(id)?.unresolved_book(hand)?)
    }

    pub(super) fn resolve_player_book(&self, id: ConnectionId, book: UnresolvedBook) -> Option<ResolvedBook> {
        let source = self.player_source(id)?;
        let pages: Option<Vec<Value>> = book.pages().iter().map(|page| self.resolve_page(&source, page)).collect();
        Some(match pages {
            Some(pages) => ResolvedBook { content: book.resolved(pages), pages_resolved: true },
            None => ResolvedBook { content: book.marked_resolved(), pages_resolved: false },
        })
    }

    pub(super) fn lectern_book(&self, id: ConnectionId, hand: i32, pos: Pos) -> Option<Value> {
        let level = self.player(id)?.level_index();
        if self.shared.world.levels[level].lectern(pos).is_none_or(|lectern| lectern.book.is_some()) {
            return None;
        }
        let book = self.player(id)?.unresolved_book(hand)?;
        Some(self.resolve_lectern_pages(level, pos, book))
    }

    pub(in crate::game) fn resolve_lecterns(&mut self) {
        for level in 0..self.shared.world.levels.len() {
            if self.shared.world.levels[level].unresolved_lecterns.is_empty() {
                continue;
            }
            for pos in std::mem::take(&mut self.shared.world.levels[level].unresolved_lecterns) {
                self.resolve_loaded_lectern(level, pos);
            }
        }
    }

    fn resolve_loaded_lectern(&mut self, level: usize, pos: Pos) {
        let lectern = self.shared.world.levels[level].lectern(pos);
        let Some(book) = lectern.and_then(|lectern| lectern.book.as_ref()).and_then(UnresolvedBook::of) else {
            return;
        };
        let content = self.resolve_lectern_pages(level, pos, book);
        self.shared.world.levels[level].set_lectern_book_content(pos, WRITTEN_BOOK_CONTENT, content);
    }

    fn resolve_lectern_pages(&self, level: usize, pos: Pos, book: UnresolvedBook) -> Value {
        let source = CommandSource::lectern(level, center(pos));
        let pages: Option<Vec<Value>> = book.pages().iter().map(|page| self.resolve_page(&source, page)).collect();
        match pages {
            Some(pages) => book.resolved(pages),
            None => book.marked_resolved(),
        }
    }

    fn resolve_page(&self, source: &CommandSource, page: &Value) -> Option<Value> {
        let Value::Record(sides) = page else {
            return Some(page.clone());
        };
        let resolve = |game: &Game, side: &Value| match side {
            Value::Nbt(text) => game.resolve_text(source, text).map(Value::Nbt),
            other => Some(other.clone()),
        };
        sides.iter().map(|side| resolve(self, side)).collect::<Option<Vec<Value>>>().map(Value::Record)
    }

    fn resolve_text(&self, source: &CommandSource, text: &Tag) -> Option<Tag> {
        let Ok(component) = decode(&Decoding::new(), text).into_result() else {
            return Some(text.clone());
        };
        match self.resolve_component(source, &component) {
            Ok(resolved) => Some(encode(&resolved)).filter(|resolved| json_length(resolved) <= PAGE_LENGTH),
            Err(_) => Some(text.clone()),
        }
    }
}
