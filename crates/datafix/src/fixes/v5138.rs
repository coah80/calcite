use crate::fix::FixFn;
use crate::layout::Ty;
use crate::tag::{get_mut, remove};

pub fn register(out: &mut Vec<(u32, FixFn)>) {
    out.push((51380, |cx| {
        cx.each(Ty::Chunk, |chunk| {
            if let Some(heightmaps) = get_mut(chunk, "Heightmaps") {
                for key in ["WORLD_SURFACE", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"] {
                    remove(heightmaps, key);
                }
            }
        });
    }));
}
