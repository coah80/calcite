use calcite_physics::{BlockHitResult, ClipBlock, ClipContext, CollisionContext};

pub use calcite_physics::ClipFluid;

use super::Level;

static EMPTY: CollisionContext = CollisionContext::Empty { fluids: false };

impl Level {
    pub fn clear_line(&self, from: [f64; 3], to: [f64; 3], collision: &CollisionContext) -> bool {
        ClipContext::clear_line(self, from, to, collision)
    }

    pub(super) fn clear_exposure(&self, first: [f64; 3], last: [f64; 3], center: [f64; 3]) -> bool {
        if self.rewound.is_some() || first == center {
            return false;
        }
        let mut low = [0; 3];
        let mut high = [0; 3];
        for i in 0..3 {
            if !first[i].is_finite() || !last[i].is_finite() || !center[i].is_finite() || first[i] > last[i] {
                return false;
            }
            let min = first[i].min(center[i]);
            let max = last[i].max(center[i]);
            if max - min > 32.0 {
                return false;
            }
            low[i] = (min - 1.0e-5).floor() as i32;
            high[i] = (max + 1.0e-5).floor() as i32;
        }
        let key = (low[0] >> 4, low[2] >> 4);
        if key != (high[0] >> 4, high[2] >> 4) || !self.is_in_world_bounds(low) || !self.is_in_world_bounds(high)
            || !self.chunk_map.has_chunk(key)
        {
            return false;
        }
        let Some(chunk) = self.loaded_chunk(key.0, key.1) else {
            return false;
        };
        let sections = (low[1] - chunk.min_y) >> 4..=(high[1] - chunk.min_y) >> 4;
        for index in sections {
            let section = &chunk.sections[index as usize];
            if section.has_only_air() {
                continue;
            }
            let base = chunk.min_y + (index << 4);
            for y in low[1].max(base)..=high[1].min(base + 15) {
                for z in low[2]..=high[2] {
                    for x in low[0]..=high[0] {
                        if !chunk.block((x & 15) as usize, y, (z & 15) as usize).is_air() {
                            return false;
                        }
                    }
                }
            }
        }
        self.touch_chunk(key);
        true
    }

    pub fn clip_colliders(&self, from: [f64; 3], to: [f64; 3]) -> BlockHitResult {
        self.clip_with(from, to, ClipBlock::Collider, ClipFluid::None)
    }

    pub fn clip_colliders_for(&self, from: [f64; 3], to: [f64; 3], collision: &CollisionContext) -> BlockHitResult {
        self.clip_for(from, to, (ClipBlock::Collider, ClipFluid::None), collision)
    }

    pub fn clip_with(&self, from: [f64; 3], to: [f64; 3], block: ClipBlock, fluid: ClipFluid) -> BlockHitResult {
        self.clip_for(from, to, (block, fluid), &EMPTY)
    }

    pub fn clip_for(&self, from: [f64; 3], to: [f64; 3], (block, fluid): (ClipBlock, ClipFluid), collision: &CollisionContext) -> BlockHitResult {
        let context = ClipContext {
            from,
            to,
            block,
            fluid,
            collision,
        };
        calcite_physics::clip(self, &context)
    }
}
