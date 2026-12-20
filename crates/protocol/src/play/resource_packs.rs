use calcite_data::packets::play::clientbound;

use crate::configuration::{ResourcePackPush, encode_resource_pack_push};
use crate::{EncodeError, PacketWriter};

pub fn resource_pack_push(push: &ResourcePackPush) -> Result<Vec<u8>, EncodeError> {
    encode_resource_pack_push(clientbound::RESOURCE_PACK_PUSH, push)
}

pub fn resource_pack_pop(id: Option<u128>) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::RESOURCE_PACK_POP);
    packet.bool(id.is_some());
    if let Some(id) = id {
        packet.uuid(id);
    }
    packet.finish()
}
