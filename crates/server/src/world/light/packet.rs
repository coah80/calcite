use calcite_data::packets::play::clientbound;
use calcite_lighting::{DataLayer, LAYER_BYTES, LevelLightEngine, LightLayer};
use calcite_protocol::{PacketWriter, varint_size, write_varint};

use super::changes::{Filters, SectionBits};

const LAYERS: [LightLayer; 2] = [LightLayer::Sky, LightLayer::Block];

pub fn light_update(engine: &LevelLightEngine, (x, z): (i32, i32), filters: &Filters) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::LIGHT_UPDATE);
    let mut bytes = packet.varint(x).varint(z).finish();
    let data = PacketLight::capture(engine, (x, z), Some(filters));
    bytes.reserve(data.len());
    data.write(&mut bytes);
    bytes
}

pub struct PacketLight {
    masks: Vec<u8>,
    layers: [Vec<DataLayer>; 2],
}

impl PacketLight {
    pub fn capture(engine: &LevelLightEngine, (x, z): (i32, i32), filters: Option<&Filters>) -> Self {
        let count = (engine.max_light_section() - engine.min_light_section()) as usize;
        let mut masks: [SectionBits; 4] = Default::default();
        let mut layers = [Vec::new(), Vec::new()];
        for index in 0..count {
            let section_y = engine.min_light_section() + index as i32;
            for (slot, layer) in LAYERS.into_iter().enumerate() {
                if filters.is_some_and(|filters| !filter(filters, layer).contains(index)) {
                    continue;
                }
                let Some(data) = engine.data_layer(layer, x, section_y, z) else { continue };
                if data.is_empty() {
                    masks[2 + slot].insert(index);
                } else {
                    masks[slot].insert(index);
                    layers[slot].push(data.clone());
                }
            }
        }
        let mut encoded = Vec::with_capacity(4 * (1 + count.div_ceil(8)));
        for mask in masks {
            let bytes = mask.to_bytes();
            write_varint(&mut encoded, bytes.len() as i32);
            encoded.extend_from_slice(&bytes);
        }
        Self { masks: encoded, layers }
    }

    pub fn len(&self) -> usize {
        let size = varint_size(LAYER_BYTES as i32) + LAYER_BYTES;
        self.masks.len() + self.layers.iter().map(|list| varint_size(list.len() as i32) + list.len() * size).sum::<usize>()
    }

    pub fn write(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.masks);
        for list in self.layers {
            write_varint(out, list.len() as i32);
            for layer in list {
                write_varint(out, LAYER_BYTES as i32);
                for y in 0..16 {
                    out.extend_from_slice(layer.plane(y));
                }
            }
        }
    }
}

fn filter(filters: &Filters, layer: LightLayer) -> &SectionBits {
    match layer {
        LightLayer::Sky => &filters.sky,
        LightLayer::Block => &filters.block,
    }
}
