use calcite_data::packets::play::serverbound;

use super::Serverbound;
use crate::reader::{DecodeError, Reader};
use crate::writer::PacketWriter;

const ON_GROUND: u8 = 1;
const HORIZONTAL_COLLISION: u8 = 2;
pub const SHIFT_INPUT: u8 = 32;
const FLYING_ABILITY: u8 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct MovePlayer {
    pub position: Option<[f64; 3]>,
    pub rotation: Option<[f32; 2]>,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MoveVehicle {
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub on_ground: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerAction {
    StopSleeping,
    StartSprinting,
    StopSprinting,
    StartRidingJump,
    StopRidingJump,
    OpenInventory,
    StartFallFlying,
}

const PLAYER_ACTIONS: [PlayerAction; 7] = [
    PlayerAction::StopSleeping,
    PlayerAction::StartSprinting,
    PlayerAction::StopSprinting,
    PlayerAction::StartRidingJump,
    PlayerAction::StopRidingJump,
    PlayerAction::OpenInventory,
    PlayerAction::StartFallFlying,
];

pub(super) fn read_move(
    reader: &mut Reader,
    has_position: bool,
    has_rotation: bool,
) -> Result<Serverbound, DecodeError> {
    let position = if has_position {
        Some([reader.f64()?, reader.f64()?, reader.f64()?])
    } else {
        None
    };
    let rotation = if has_rotation {
        Some([reader.f32()?, reader.f32()?])
    } else {
        None
    };
    let flags = reader.u8()?;
    Ok(Serverbound::MovePlayer(MovePlayer {
        position,
        rotation,
        on_ground: flags & ON_GROUND != 0,
        horizontal_collision: flags & HORIZONTAL_COLLISION != 0,
    }))
}

pub(super) fn read_move_vehicle(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::MoveVehicle(MoveVehicle {
        position: [reader.f64()?, reader.f64()?, reader.f64()?],
        rotation: [reader.f32()?, reader.f32()?],
        on_ground: reader.bool()?,
    }))
}

pub fn move_vehicle(movement: &MoveVehicle) -> Vec<u8> {
    let [x, y, z] = movement.position;
    let [yaw, pitch] = movement.rotation;
    PacketWriter::new(serverbound::MOVE_VEHICLE)
        .f64(x)
        .f64(y)
        .f64(z)
        .f32(yaw)
        .f32(pitch)
        .bool(movement.on_ground)
        .finish()
}

pub fn paddle_boat(left: bool, right: bool) -> Vec<u8> {
    PacketWriter::new(serverbound::PADDLE_BOAT).bool(left).bool(right).finish()
}

pub fn spectator_action(entity: Option<i32>) -> Vec<u8> {
    PacketWriter::new(serverbound::SPECTATOR_ACTION).varint(entity.map_or(0, |id| id + 1)).finish()
}

pub fn teleport_to_entity(uuid: u128) -> Vec<u8> {
    PacketWriter::new(serverbound::TELEPORT_TO_ENTITY).uuid(uuid).finish()
}

pub(super) fn read_input(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let flags = reader.u8()?;
    Ok(Serverbound::PlayerInput {
        shift: flags & SHIFT_INPUT != 0,
        flags,
    })
}

pub(super) fn read_command(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    reader.varint()?;
    let action = usize::try_from(reader.varint()?)
        .ok()
        .and_then(|index| PLAYER_ACTIONS.get(index))
        .ok_or(DecodeError::BadEnum)?;
    let data = reader.varint()?;
    Ok(Serverbound::PlayerCommand(*action, data))
}

pub(super) fn read_abilities(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let flags = reader.u8()?;
    Ok(Serverbound::PlayerAbilities {
        flying: flags & FLYING_ABILITY != 0,
    })
}

pub fn move_player(movement: &MovePlayer) -> Vec<u8> {
    let id = match (movement.position, movement.rotation) {
        (Some(_), None) => serverbound::MOVE_PLAYER_POS,
        (Some(_), Some(_)) => serverbound::MOVE_PLAYER_POS_ROT,
        (None, Some(_)) => serverbound::MOVE_PLAYER_ROT,
        (None, None) => serverbound::MOVE_PLAYER_STATUS_ONLY,
    };
    let mut packet = PacketWriter::new(id);
    if let Some([x, y, z]) = movement.position {
        packet.f64(x).f64(y).f64(z);
    }
    if let Some([yaw, pitch]) = movement.rotation {
        packet.f32(yaw).f32(pitch);
    }
    let mut flags = 0;
    if movement.on_ground {
        flags |= ON_GROUND;
    }
    if movement.horizontal_collision {
        flags |= HORIZONTAL_COLLISION;
    }
    packet.u8(flags).finish()
}

pub fn player_input(shift: bool) -> Vec<u8> {
    player_input_flags(if shift { SHIFT_INPUT } else { 0 })
}

pub fn player_input_flags(flags: u8) -> Vec<u8> {
    PacketWriter::new(serverbound::PLAYER_INPUT).u8(flags).finish()
}

pub fn player_command(entity_id: i32, action: PlayerAction) -> Vec<u8> {
    player_command_with(entity_id, action, 0)
}

pub fn player_command_with(entity_id: i32, action: PlayerAction, data: i32) -> Vec<u8> {
    let index = PLAYER_ACTIONS
        .iter()
        .position(|known| *known == action)
        .expect("every action is listed");
    PacketWriter::new(serverbound::PLAYER_COMMAND)
        .varint(entity_id)
        .varint(index as i32)
        .varint(data)
        .finish()
}

pub fn set_carried_item(slot: i16) -> Vec<u8> {
    PacketWriter::new(serverbound::SET_CARRIED_ITEM)
        .i16(slot)
        .finish()
}

pub fn player_abilities_request(flying: bool) -> Vec<u8> {
    let flags = if flying { FLYING_ABILITY } else { 0 };
    PacketWriter::new(serverbound::PLAYER_ABILITIES)
        .u8(flags)
        .finish()
}

pub fn client_tick_end() -> Vec<u8> {
    PacketWriter::new(serverbound::CLIENT_TICK_END).finish()
}
