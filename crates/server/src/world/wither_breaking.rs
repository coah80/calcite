use std::sync::LazyLock;

use calcite_data::BlockState;

use super::tags::{BLOCK_REGISTRY, Tag};

const WITHER_IMMUNE: &str = "minecraft:wither_immune";
pub const BREAK_EVENT: i32 = 1022;

static WITHER_IMMUNE_BLOCKS: LazyLock<Tag> = LazyLock::new(|| Tag::load(BLOCK_REGISTRY, WITHER_IMMUNE));

pub fn wither_can_destroy(state: BlockState) -> bool {
    !state.is_air() && !WITHER_IMMUNE_BLOCKS.contains(state)
}
