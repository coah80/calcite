use std::cell::RefCell;
use std::sync::Arc;

use calcite_data::packets::play::clientbound;
use calcite_nbt::Tag;
use calcite_protocol::{Compressor, MAX_UNCOMPRESSED, PacketWriter, varint_size, write_varint};
use calcite_world::{Container, HeightmapKind, Palette};
use tokio::sync::watch;

use super::light::PacketLight;
use super::workers::Work;
use super::{Slot, World};
use crate::messages::SharedPacket;

const CLIENT_HEIGHTMAPS: [(i32, HeightmapKind); 3] = [
    (1, HeightmapKind::WorldSurface),
    (5, HeightmapKind::MotionBlockingNoLeaves),
    (4, HeightmapKind::MotionBlocking),
];
const EMPTY_NBT: u8 = 0;

thread_local! {
    static COMPRESSOR: RefCell<Compressor> = RefCell::default();
}

pub struct ChunkPacket {
    pub len: usize,
    ready: watch::Receiver<Option<Arc<SharedPacket>>>,
}

impl ChunkPacket {
    pub async fn resolve(&self) -> Result<Arc<SharedPacket>, String> {
        let mut ready = self.ready.clone();
        let packet = ready.wait_for(Option::is_some).await.map_err(|_| "chunk encoder stopped".to_owned())?;
        Ok(Arc::clone(packet.as_ref().expect("a completed packet")))
    }
}

impl World {
    pub fn chunk_packet(&mut self, level: usize, x: i32, z: i32, threshold: Option<usize>) -> Option<Arc<ChunkPacket>> {
        if !self.is_sendable(level, x, z) {
            return None;
        }
        let level = &mut self.levels[level];
        let Slot::Loaded { chunk, entities, packet, .. } = level.chunks.get(&(x, z))?;
        let share = entities.len() == 0;
        if share && let Some(alive) = packet.as_ref().and_then(std::sync::Weak::upgrade) {
            return Some(alive);
        }
        let mut updates = PacketWriter::new(entities.len() as i32);
        for entity in entities.iter() {
            let [x, y, z] = entity.pos;
            updates.u8((((x & 15) << 4) | (z & 15)) as u8).i16(y as i16).varint(i32::from(entity.kind));
            let tag = entity.update_tag();
            if tag.is_empty() {
                updates.u8(EMPTY_NBT);
            } else {
                updates.nbt(&Tag::Compound(tag));
            }
        }
        let updates = updates.finish();
        let sections = chunk.sections.clone();
        let heights = CLIENT_HEIGHTMAPS.map(|(id, kind)| (id, Arc::clone(&chunk.heightmaps[kind as usize])));
        let light = PacketLight::capture(level.light.engine(), (x, z), None);
        let section_len = sections.iter().map(|s| 4 + container_len(&s.blocks) + container_len(&s.biomes)).sum::<usize>();
        let height_len = heights.iter().map(|(id, data)| {
            varint_size(*id) + varint_size(data.len() as i32) + data.len() * 8
        }).sum::<usize>();
        let len = varint_size(clientbound::LEVEL_CHUNK_WITH_LIGHT) + 8 + varint_size(heights.len() as i32)
            + height_len + varint_size(section_len as i32) + section_len + updates.len() + light.len();
        let (reply, ready) = watch::channel(None);
        let pending = Arc::new(ChunkPacket { len, ready });
        if share && let Some(kept) = level.chunks.kept_mut(&(x, z)) {
            *kept.packet = Some(Arc::downgrade(&pending));
        }
        self.workers.sender().send(Work::Packet(len, Box::new(move || {
            if reply.is_closed() {
                return;
            }
            let mut out = Vec::with_capacity(len);
            write_varint(&mut out, clientbound::LEVEL_CHUNK_WITH_LIGHT);
            out.extend_from_slice(&x.to_be_bytes());
            out.extend_from_slice(&z.to_be_bytes());
            write_varint(&mut out, heights.len() as i32);
            for (id, data) in heights {
                write_varint(&mut out, id);
                write_varint(&mut out, data.len() as i32);
                for &long in data.iter() {
                    out.extend_from_slice(&long.to_be_bytes());
                }
            }
            write_varint(&mut out, section_len as i32);
            for section in sections {
                out.extend_from_slice(&section.non_air.to_be_bytes());
                out.extend_from_slice(&section.fluids.to_be_bytes());
                write_container(&mut out, &section.blocks);
                write_container(&mut out, &section.biomes);
            }
            out.extend_from_slice(&updates);
            light.write(&mut out);
            debug_assert_eq!(out.len(), len);
            let packet = SharedPacket::new(out);
            if let Some(threshold) = threshold.filter(|&threshold| len >= threshold && len <= MAX_UNCOMPRESSED) {
                packet.encoded(threshold, |bytes| {
                    let mut encoded = Vec::new();
                    COMPRESSOR.with_borrow_mut(|codec| codec.encode(bytes, threshold, &mut encoded))
                        .expect("packet length fits the compression limit");
                    encoded.into_boxed_slice()
                });
            }
            let _ = reply.send(Some(packet));
        })));
        Some(pending)
    }
}

fn container_len(container: &Container) -> usize {
    let palette = match &container.palette {
        Palette::Single(value) => varint_size(*value as i32),
        Palette::Indirect(entries) => {
            varint_size(entries.len() as i32) + entries.iter().map(|&entry| varint_size(entry as i32)).sum::<usize>()
        }
        Palette::Global => 0,
    };
    1 + palette + container.wire_longs() * 8
}

pub(super) fn write_container(out: &mut Vec<u8>, container: &Container) {
    out.push(container.bits);
    match &container.palette {
        Palette::Single(value) => write_varint(out, *value as i32),
        Palette::Indirect(entries) => {
            write_varint(out, entries.len() as i32);
            for &entry in entries {
                write_varint(out, entry as i32);
            }
        }
        Palette::Global => {}
    }
    container.write_longs(out);
}
