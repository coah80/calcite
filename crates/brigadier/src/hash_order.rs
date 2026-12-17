use std::collections::HashMap;

use calcite_java_core::{GrowingHashSet, JavaHash, string_hash};

use crate::context::StringRange;
use crate::suggestion::Suggestion;

const HASH_SEED: i32 = 1;
const HASH_MULTIPLIER: i32 = 31;
const NO_TOOLTIP_HASH: i32 = 0;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Slot {
    index: usize,
    hash: i32,
}

impl JavaHash for Slot {
    fn java_hash(&self) -> i32 {
        self.hash
    }
}

pub fn hash_set_order<M: PartialEq>(command: &str, suggestions: impl IntoIterator<Item = Suggestion<M>>) -> Vec<Suggestion<M>> {
    let mut unique: Vec<Suggestion<M>> = Vec::new();
    let mut by_text: HashMap<(usize, usize, String), Vec<usize>> = HashMap::new();
    let mut set = GrowingHashSet::default();
    for suggestion in suggestions {
        let key = (suggestion.range.start, suggestion.range.end, suggestion.text.clone());
        let same = by_text.entry(key).or_default();
        if same.iter().any(|&index| unique[index] == suggestion) {
            continue;
        }
        let index = unique.len();
        same.push(index);
        set.insert(Slot { index, hash: suggestion_hash(command, &suggestion) });
        unique.push(suggestion);
    }
    let mut slots: Vec<Option<Suggestion<M>>> = unique.into_iter().map(Some).collect();
    set.into_ordered().into_iter().filter_map(|slot| slots[slot.index].take()).collect()
}

fn suggestion_hash<M>(command: &str, suggestion: &Suggestion<M>) -> i32 {
    let plain = objects_hash(&[range_hash(command, suggestion.range), string_hash(&suggestion.text), NO_TOOLTIP_HASH]);
    match suggestion.integer {
        Some(value) => objects_hash(&[plain, value]),
        None => plain,
    }
}

fn range_hash(command: &str, range: StringRange) -> i32 {
    objects_hash(&[utf16_offset(command, range.start), utf16_offset(command, range.end)])
}

fn utf16_offset(command: &str, offset: usize) -> i32 {
    command[..offset].encode_utf16().count() as i32
}

fn objects_hash(values: &[i32]) -> i32 {
    values
        .iter()
        .fold(HASH_SEED, |hash, &value| hash.wrapping_mul(HASH_MULTIPLIER).wrapping_add(value))
}
