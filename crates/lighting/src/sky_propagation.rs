use calcite_data::BlockState;

use crate::chunk::{ChunkCache, LightChunkGetter};
use crate::engine::{LayerKind, LightEngine, Source};
use crate::occlusion::{opacity, shape_occludes};
use crate::pos::{Direction, Node, block_node, section_node};
use crate::queue::{
    decrease_skip_one_direction, from_level, increase_only_one_direction, increase_skip_one_direction, is_from_empty_shape,
    propagates,
};
use crate::sky_storage::SkyLayer;

impl LayerKind for SkyLayer {
    fn check_node<G: LightChunkGetter>(engine: &mut LightEngine<Self>, chunks: &mut ChunkCache<G>, node: i64) {
        engine.check_sky_node(chunks, node);
    }

    fn propagate_increase<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
        level: u8,
    ) {
        let mut from_state = None;
        let empty_below = engine.empty_sections_below_if_at_border(from.node);
        for direction in Direction::ALL {
            if !propagates(entry, direction) {
                continue;
            }
            let (to, Some((slot, to_index))) = engine.neighbor(from, direction) else {
                continue;
            };
            let to_level = engine.storage.level(slot, to_index);
            if level <= to_level + 1 {
                continue;
            }
            let to_state = chunks.state(to).light();
            let new_level = i32::from(level) - i32::from(opacity(to_state));
            if new_level <= i32::from(to_level) {
                continue;
            }
            let from_light = *from_state.get_or_insert_with(|| {
                if is_from_empty_shape(entry) { BlockState::AIR.light() } else { chunks.state(from.node).light() }
            });
            if shape_occludes(from_light, to_state, direction) {
                continue;
            }
            let new_level = new_level as u8;
            engine.storage.set_level(slot, to_index, new_level);
            if new_level > 1 {
                engine.spread.push(
                    slot, to_index,
                    increase_skip_one_direction(new_level, to_state.is_empty_shape(), direction.opposite()),
                );
            }
            engine.propagate_from_empty_sections(to, direction, new_level, true, empty_below);
        }
    }

    fn propagate_decrease<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        _chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
    ) {
        let empty_below = engine.empty_sections_below_if_at_border(from.node);
        let old_level = from_level(entry);
        for direction in Direction::ALL {
            if !propagates(entry, direction) {
                continue;
            }
            let (to, Some((slot, to_index))) = engine.neighbor(from, direction) else {
                continue;
            };
            let to_level = engine.storage.level(slot, to_index);
            if to_level == 0 {
                continue;
            }
            if to_level < old_level {
                engine.storage.set_level(slot, to_index, 0);
                engine.enqueue_decrease(to.pack(), decrease_skip_one_direction(to_level, direction.opposite()));
                engine.propagate_from_empty_sections(to, direction, to_level, false, empty_below);
            } else {
                engine.enqueue_increase(to.pack(), increase_only_one_direction(to_level, false, direction.opposite()));
            }
        }
    }
}

impl LightEngine<SkyLayer> {
    fn empty_sections_below_if_at_border(&mut self, node: Node) -> i32 {
        let y = node.y;
        if y & 15 != 0 {
            return 0;
        }
        let (x, z) = (node.x, node.z);
        let (local_x, local_z) = (x & 15, z & 15);
        if local_x != 0 && local_x != 15 && local_z != 0 && local_z != 15 {
            return 0;
        }
        let (section_x, section_y, section_z) = (x >> 4, y >> 4, z >> 4);
        let mut empty = 0;
        while !self.storage.storing(section_node(section_x, section_y - empty - 1, section_z))
            && self.storage.has_light_data_at_or_below(section_y - empty - 1)
        {
            empty += 1;
        }
        empty
    }

    fn propagate_from_empty_sections(&mut self, to: Node, direction: Direction, level: u8, increase: bool, empty_below: i32) {
        if empty_below == 0 {
            return;
        }
        let (x, z) = (to.x, to.z);
        if !crossed_section_edge(direction, x & 15, z & 15) {
            return;
        }
        let mut section_y = (to.y >> 4) - 1;
        let bottom = section_y - empty_below + 1;
        while section_y >= bottom {
            if let Some(slot) = self.storage.slot(section_node(x >> 4, section_y, z >> 4)) {
                let min_y = section_y << 4;
                for local_y in (0..16).rev() {
                    let index = (local_y << 8 | (z & 15) << 4 | x & 15) as usize;
                    if increase {
                        self.storage.set_level(slot, index, level);
                        if level > 1 {
                            self.spread.push(slot, index, increase_skip_one_direction(level, true, direction.opposite()));
                        }
                    } else {
                        self.storage.set_level(slot, index, 0);
                        self.enqueue_decrease(block_node(x, min_y + local_y, z), decrease_skip_one_direction(level, direction.opposite()));
                    }
                }
            }
            section_y -= 1;
        }
    }
}

fn crossed_section_edge(direction: Direction, x: i32, z: i32) -> bool {
    match direction {
        Direction::North => z == 15,
        Direction::South => z == 0,
        Direction::West => x == 15,
        Direction::East => x == 0,
        Direction::Down | Direction::Up => false,
    }
}
