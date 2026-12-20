use super::Entities;
use super::entity::Entity;
use super::sections::chunk_of_key;
use crate::game::Game;
use crate::world::pos_hash::PosSet;

type ChunkPos = (i32, i32);

#[derive(Default)]
pub struct Visibility {
    accessible: Option<PosSet<ChunkPos>>,
    changes: Vec<(i32, bool)>,
}

impl Entities {
    pub(super) fn tracking_pending(&self) -> bool {
        !self.visibility.changes.is_empty()
    }

    pub fn sectioned() -> Entities {
        let mut store = Entities::default();
        store.visibility.accessible = Some(PosSet::default());
        store
    }

    pub fn accessible_section(&self, section: i64) -> bool {
        let chunk = chunk_of_key(section);
        self.visibility.accessible.as_ref().is_none_or(|accessible| accessible.contains(&chunk)) || self.ticking_chunks.contains(&chunk)
    }

    pub fn accessible(&self, id: i32) -> bool {
        self.players.contains_key(&id) || self.members.get(&id).is_some_and(|entity| self.accessible_section(entity.section))
    }

    pub fn visible(&self, id: i32) -> Option<&Entity> {
        self.members.get(&id).map(|entity| &**entity).filter(|entity| self.accessible_section(entity.section))
    }

    pub(super) fn note_section_change(&mut self, id: i32, from: i64, to: i64) {
        if self.players.contains_key(&id) {
            return;
        }
        let (was, is) = (self.accessible_section(from), self.accessible_section(to));
        if was != is {
            self.visibility.changes.push((id, is));
        }
    }

    fn set_chunk_accessible(&mut self, chunk: ChunkPos, shown: bool) {
        self.watching_access(chunk, |store| {
            if let Some(accessible) = store.visibility.accessible.as_mut() {
                if shown {
                    accessible.insert(chunk);
                } else {
                    accessible.remove(&chunk);
                }
            }
        });
    }

    pub(super) fn watching_access(&mut self, chunk: ChunkPos, change: impl FnOnce(&mut Entities)) {
        let ids: Vec<i32> = self.sections.in_chunk(chunk).into_iter().filter(|id| !self.players.contains_key(id)).collect();
        let before: Vec<bool> = ids.iter().map(|&id| self.accessible(id)).collect();
        change(self);
        for (id, was) in ids.into_iter().zip(before) {
            if self.accessible(id) != was {
                self.visibility.changes.push((id, !was));
            }
        }
    }
}

impl Game {
    pub(in crate::game) fn chunk_accessibility(&mut self, level: usize, chunk: ChunkPos, shown: bool) {
        self.entities[level].set_chunk_accessible(chunk, shown);
        self.apply_tracking_changes(level);
    }

    pub(in crate::game) fn apply_tracking_changes(&mut self, level: usize) {
        for (id, tracked) in std::mem::take(&mut self.entities[level].visibility.changes) {
            if tracked {
                self.start_tracking_entity(level, id, None);
            } else {
                self.stop_tracking_entity(level, id);
            }
        }
    }
}
