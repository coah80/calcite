use calcite_data::Direction;
use calcite_data::packets::play::{clientbound, serverbound};

use super::Serverbound;
use super::tracking::{read_lp_vec3, write_lp_vec3};
use crate::reader::{DecodeError, Reader};
use crate::writer::PacketWriter;

const HANDS: i32 = 2;
const IDENTIFIER_CHARS: usize = 32767;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockHit {
    pub pos: [i32; 3],
    pub direction: Direction,
    pub cursor: [f32; 3],
    pub inside: bool,
    pub world_border: bool,
}

impl BlockHit {
    pub fn location(&self) -> [f64; 3] {
        [0, 1, 2].map(|axis| f64::from(self.pos[axis]) + f64::from(self.cursor[axis]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UseItemOnRequest {
    pub hand: i32,
    pub hit: BlockHit,
    pub sequence: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UseItemRequest {
    pub hand: i32,
    pub sequence: i32,
    pub yaw: f32,
    pub pitch: f32,
}

pub use calcite_data::unpack_block_position;

pub fn pack_position([x, y, z]: [i32; 3]) -> i64 {
    calcite_data::pack_block_position(x,y,z)
}

fn wrapped_direction(index: i32) -> Direction {
    Direction::ALL[index.rem_euclid(Direction::ALL.len() as i32) as usize]
}

fn hand(index: i32) -> i32 {
    if (0..HANDS).contains(&index) { index } else { 0 }
}

pub(super) fn read_use_item_on(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let hand = hand(reader.varint()?);
    let pos = unpack_block_position(reader.i64()?);
    let direction = wrapped_direction(reader.varint()?);
    let cursor = [reader.f32()?, reader.f32()?, reader.f32()?];
    let inside = reader.bool()?;
    let world_border = reader.bool()?;
    let sequence = reader.varint()?;
    Ok(Serverbound::UseItemOn(UseItemOnRequest {
        hand,
        hit: BlockHit {
            pos,
            direction,
            cursor,
            inside,
            world_border,
        },
        sequence,
    }))
}

pub(super) fn read_use_item(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::UseItem(UseItemRequest {
        hand: hand(reader.varint()?),
        sequence: reader.varint()?,
        yaw: reader.f32()?,
        pitch: reader.f32()?,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractRequest {
    pub entity: i32,
    pub hand: i32,
    pub location: [f64; 3],
    pub secondary: bool,
}

pub(super) fn read_attack(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::Attack(reader.varint()?))
}

pub(super) fn read_interact(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::Interact(InteractRequest {
        entity: reader.varint()?,
        hand: hand(reader.varint()?),
        location: read_lp_vec3(reader)?,
        secondary: reader.bool()?,
    }))
}

pub fn attack(entity: i32) -> Vec<u8> {
    PacketWriter::new(serverbound::ATTACK).varint(entity).finish()
}

pub fn interact(request: &InteractRequest) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::INTERACT);
    packet.varint(request.entity).varint(request.hand);
    write_lp_vec3(&mut packet, request.location);
    packet.bool(request.secondary).finish()
}

pub(super) fn read_pick_item_from_block(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::PickItemFromBlock {
        pos: unpack_block_position(reader.i64()?),
        include_data: reader.bool()?,
    })
}

pub fn use_item_on(request: &UseItemOnRequest) -> Vec<u8> {
    let hit = &request.hit;
    PacketWriter::new(serverbound::USE_ITEM_ON)
        .varint(request.hand)
        .i64(pack_position(hit.pos))
        .varint(hit.direction as i32)
        .f32(hit.cursor[0])
        .f32(hit.cursor[1])
        .f32(hit.cursor[2])
        .bool(hit.inside)
        .bool(hit.world_border)
        .varint(request.sequence)
        .finish()
}

pub fn use_item(request: &UseItemRequest) -> Vec<u8> {
    PacketWriter::new(serverbound::USE_ITEM)
        .varint(request.hand)
        .varint(request.sequence)
        .f32(request.yaw)
        .f32(request.pitch)
        .finish()
}

pub fn pick_item_from_block(pos: [i32; 3], include_data: bool) -> Vec<u8> {
    PacketWriter::new(serverbound::PICK_ITEM_FROM_BLOCK)
        .i64(pack_position(pos))
        .bool(include_data)
        .finish()
}

pub fn block_changed_ack(sequence: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::BLOCK_CHANGED_ACK).varint(sequence).finish()
}

pub fn block_destruction(entity_id: i32, pos: [i32; 3], progress: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::BLOCK_DESTRUCTION)
        .varint(entity_id)
        .i64(pack_position(pos))
        .u8(progress as u8)
        .finish()
}

pub fn cooldown(group: &str, duration: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::COOLDOWN)
        .utf(group, IDENTIFIER_CHARS)
        .expect("an identifier fits a cooldown packet")
        .varint(duration)
        .finish()
}

pub const SIGN_LINES: usize = 4;
const SIGN_LINE_LENGTH: usize = 384;

pub(super) fn read_sign_update(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let pos = unpack_block_position(reader.i64()?);
    let mut lines = Vec::with_capacity(SIGN_LINES);
    for _ in 0..SIGN_LINES {
        lines.push(reader.utf(SIGN_LINE_LENGTH)?);
    }
    Ok(Serverbound::SignUpdate { pos, lines, slot: reader.varint()? })
}

pub fn sign_update(pos: [i32; 3], lines: &[&str; SIGN_LINES], slot: i32) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::SIGN_UPDATE);
    packet.i64(pack_position(pos));
    for line in lines {
        packet.utf(line, SIGN_LINE_LENGTH).expect("sign lines fit");
    }
    packet.varint(slot).finish()
}

pub fn open_sign_editor(position: i64, slot: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::OPEN_SIGN_EDITOR).i64(position).varint(slot).finish()
}

pub fn game_test_highlight_pos(absolute: [i32; 3], relative: [i32; 3]) -> Vec<u8> {
    PacketWriter::new(clientbound::GAME_TEST_HIGHLIGHT_POS)
        .i64(pack_position(absolute))
        .i64(pack_position(relative))
        .finish()
}
