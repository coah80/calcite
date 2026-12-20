use std::mem;
use std::ops::RangeInclusive;
use std::sync::Arc;

use calcite_lighting::{DataLayer, LightLayer};
use calcite_world::SavedLight;

use super::changes::SectionBits;
use crate::world::{Level, Slot};

pub struct Dirty {
    min_section: i32,
    count: usize,
    chunks: crate::world::pos_hash::PosMap<(i32, i32), SectionBits>,
}

impl Dirty {
    pub fn new(min_section: i32, count: usize) -> Dirty {
        Dirty {
            min_section,
            count,
            chunks: Default::default(),
        }
    }

    pub fn sections(&mut self, chunk: (i32, i32), sections: RangeInclusive<i32>) {
        let bits = self.chunks.entry(chunk).or_default();
        for section in sections {
            if let Ok(index) = usize::try_from(section - self.min_section)
                && index < self.count
            {
                bits.insert(index);
            }
        }
    }

    pub fn column(&mut self, chunk: (i32, i32)) {
        let count = self.count;
        self.chunks.entry(chunk).or_default().insert_range(count);
    }
}

impl Level {
    pub(super) fn sync_light(&mut self) {
        let dirty = mem::take(&mut self.light.dirty.chunks);
        let min_section = self.light.dirty.min_section;
        for ((x, z), sections) in dirty {
            let chunk = match (self.chunks.get_mut(&(x, z)), self.protos.get_mut(&(x, z))) {
                (Some(Slot::Loaded { chunk, packet, .. }), _) => {
                    *packet = None;
                    Arc::make_mut(chunk)
                }
                (None, Some(proto)) => &mut proto.chunk,
                (None, None) => {
                    if self.light.status.contains_key(&(x, z)) {
                        self.light.dirty.chunks.insert((x, z), sections);
                    }
                    continue;
                }
            };
            chunk.kept.light_correct = self.light.light_correct((x, z));
            for index in sections.iter() {
                let section_y = min_section + index as i32;
                let engine = &self.light.engine;
                let count = chunk.sections.len() + 2;
                store(&mut chunk.block_light, index, count, engine.data_layer(LightLayer::Block, x, section_y, z));
                store(&mut chunk.sky_light, index, count, engine.data_layer(LightLayer::Sky, x, section_y, z));
            }
        }
    }
}

fn store(layers: &mut Vec<Option<SavedLight>>, index: usize, count: usize, layer: Option<&DataLayer>) {
    let layer = layer.filter(|layer| !layer.is_empty());
    if layers.is_empty() && layer.is_some() {
        layers.resize(count, None);
    }
    if let Some(slot) = layers.get_mut(index) {
        *slot = layer.map(|data| match data.packed() {
            Some(planes) => SavedLight::Planes(planes.clone()),
            None => SavedLight::Dense(data.shared()),
        });
    }
}
