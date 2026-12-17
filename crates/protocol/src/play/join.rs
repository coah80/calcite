use calcite_data::packets::play::clientbound;

use super::chat::{ChatSession, write_session};
use crate::component::Component;
use crate::profile::{Property, write_properties};
use crate::reader::MAX_STRING;
use crate::writer::{EncodeError, PacketWriter};

const MAX_NAME: usize = 16;
const ALL_PLAYER_INFO_ACTIONS: u8 = 0xff;
pub const ADD_PLAYER: u8 = 0x01;
pub const UPDATE_LISTED: u8 = 0x08;
pub const INITIALIZE_CHAT: u8 = 0x02;
pub const UPDATE_GAME_MODE: u8 = 0x04;
pub const UPDATE_LATENCY: u8 = 0x10;
pub const UPDATE_DISPLAY_NAME: u8 = 0x20;
pub const UPDATE_LIST_ORDER: u8 = 0x40;
pub const UPDATE_HAT: u8 = 0x80;
const HAT_PART: u8 = 0x40;

pub struct SpawnInfo<'a> {
    pub dimension_type: Option<i32>,
    pub dimension: &'a str,
    pub game_type: i32,
    pub previous_game_type: Option<i32>,
    pub is_flat: bool,
    pub last_death: Option<(&'a str, i64)>,
    pub portal_cooldown: i32,
    pub sea_level: i32,
}

pub struct Login<'a> {
    pub entity_id: i32,
    pub hardcore: bool,
    pub levels: &'a [&'a str],
    pub max_players: i32,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub reduced_debug_info: bool,
    pub show_death_screen: bool,
    pub limited_crafting: bool,
    pub spawn: SpawnInfo<'a>,
    pub online_mode: bool,
    pub enforces_secure_chat: bool,
}

pub fn login(login: &Login) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::LOGIN);
    packet
        .i32(login.entity_id)
        .bool(login.hardcore)
        .varint(login.levels.len() as i32);
    for level in login.levels {
        packet.utf(level, MAX_STRING)?;
    }
    packet
        .varint(login.max_players)
        .varint(login.view_distance)
        .varint(login.simulation_distance)
        .bool(login.reduced_debug_info)
        .bool(login.show_death_screen)
        .bool(login.limited_crafting);
    write_spawn_info(&mut packet, &login.spawn)?;
    packet
        .bool(login.online_mode)
        .bool(login.enforces_secure_chat);
    Ok(packet.finish())
}

pub(super) fn write_spawn_info(packet: &mut PacketWriter, spawn: &SpawnInfo) -> Result<(), EncodeError> {
    packet
        .varint(spawn.dimension_type.ok_or(EncodeError::UnregisteredHolder)?)
        .utf(spawn.dimension, MAX_STRING)?
        .varint(spawn.game_type)
        .varint(
            spawn
                .previous_game_type
                .map_or(0, |game_type| game_type + 1),
        )
        .bool(spawn.is_flat)
        .bool(spawn.last_death.is_some());
    if let Some((dimension, position)) = spawn.last_death {
        packet.utf(dimension, MAX_STRING)?.i64(position);
    }
    packet.varint(spawn.portal_cooldown).varint(spawn.sea_level);
    Ok(())
}

pub fn change_difficulty(difficulty: u8, locked: bool) -> Vec<u8> {
    PacketWriter::new(clientbound::CHANGE_DIFFICULTY)
        .u8(difficulty)
        .bool(locked)
        .finish()
}

pub fn player_abilities(flags: u8, flying_speed: f32, walking_speed: f32) -> Vec<u8> {
    PacketWriter::new(clientbound::PLAYER_ABILITIES)
        .u8(flags)
        .f32(flying_speed)
        .f32(walking_speed)
        .finish()
}

pub fn set_held_slot(slot: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_HELD_SLOT)
        .varint(slot)
        .finish()
}

pub fn entity_event(entity_id: i32, event: u8) -> Vec<u8> {
    PacketWriter::new(clientbound::ENTITY_EVENT)
        .i32(entity_id)
        .u8(event)
        .finish()
}

pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub relatives: i32,
}

pub fn player_position(teleport_id: i32, position: &Position) -> Vec<u8> {
    player_position_with_motion(teleport_id,position,[0.0;3])
}

pub fn player_position_with_motion(teleport_id:i32,position:&Position,motion:[f64;3])->Vec<u8>{
    PacketWriter::new(clientbound::PLAYER_POSITION)
        .varint(teleport_id)
        .f64(position.x)
        .f64(position.y)
        .f64(position.z)
        .f64(motion[0])
        .f64(motion[1])
        .f64(motion[2])
        .f32(position.yaw)
        .f32(position.pitch)
        .i32(position.relatives)
        .finish()
}

pub fn server_data(motd: &Component, favicon: Option<&[u8]>) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SERVER_DATA);
    packet.nbt(&motd.to_nbt()).bool(favicon.is_some());
    if let Some(favicon) = favicon {
        packet.varint(favicon.len() as i32).bytes(favicon);
    }
    packet.finish()
}

pub struct PlayerEntry<'a> {
    pub id: u128,
    pub name: &'a str,
    pub properties: &'a [Property],
    pub chat_session: Option<&'a ChatSession>,
    pub game_type: i32,
    pub latency: i32,
    pub display_name: Option<&'a calcite_nbt::Tag>,
    pub list_order: i32,
    pub skin_parts: u8,
}

pub fn player_info_add(entries: &[PlayerEntry]) -> Result<Vec<u8>, EncodeError> {
    player_info_update(ALL_PLAYER_INFO_ACTIONS, entries.iter().map(|entry| (entry, true)))
}

pub fn player_info_update<'a, 'b: 'a>(
    actions: u8, entries: impl ExactSizeIterator<Item = (&'a PlayerEntry<'b>, bool)>,
) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_INFO_UPDATE);
    packet.u8(actions).varint(entries.len() as i32);
    for (entry, listed) in entries {
        packet.uuid(entry.id);
        if actions & ADD_PLAYER != 0 {
            packet.utf(entry.name, MAX_NAME)?;
            write_properties(&mut packet, entry.properties)?;
        }
        if actions & INITIALIZE_CHAT != 0 { write_nullable_session(&mut packet, entry.chat_session); }
        if actions & UPDATE_GAME_MODE != 0 { packet.varint(entry.game_type); }
        if actions & UPDATE_LISTED != 0 { packet.bool(listed); }
        if actions & UPDATE_LATENCY != 0 { packet.varint(entry.latency); }
        list_fields(&mut packet, actions, entry.display_name, entry.list_order)?;
        if actions & UPDATE_HAT != 0 { packet.bool(shows_hat(entry.skin_parts)); }
    }
    Ok(packet.finish())
}

fn list_fields(packet: &mut PacketWriter, actions: u8, name: Option<&calcite_nbt::Tag>, order: i32) -> Result<(), EncodeError> {
    if actions & UPDATE_DISPLAY_NAME != 0 {
        packet.bool(name.is_some());
        if let Some(name) = name { packet.checked_nbt(name)?; }
    }
    if actions & UPDATE_LIST_ORDER != 0 { packet.varint(order); }
    Ok(())
}

pub fn player_info_list(id: u128, name: Option<&calcite_nbt::Tag>, order: i32) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_INFO_UPDATE);
    packet.u8(UPDATE_DISPLAY_NAME | UPDATE_LIST_ORDER).varint(1).uuid(id);
    list_fields(&mut packet, UPDATE_DISPLAY_NAME | UPDATE_LIST_ORDER, name, order)?;
    Ok(packet.finish())
}

pub fn custom_chat_completions(action: i32, entries: &[&str]) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::CUSTOM_CHAT_COMPLETIONS);
    packet.varint(action).varint(entries.len() as i32);
    for entry in entries {
        packet.utf(entry, MAX_STRING)?;
    }
    Ok(packet.finish())
}

pub fn tab_list(header: &calcite_nbt::Tag, footer: &calcite_nbt::Tag) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::TAB_LIST);
    packet.checked_nbt(header)?.checked_nbt(footer)?;
    Ok(packet.finish())
}

pub fn player_info_initialize_chat(id: u128, session: Option<&ChatSession>) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_INFO_UPDATE);
    packet.u8(INITIALIZE_CHAT).varint(1).uuid(id);
    write_nullable_session(&mut packet, session);
    packet.finish()
}

fn write_nullable_session(packet: &mut PacketWriter, session: Option<&ChatSession>) {
    packet.bool(session.is_some());
    if let Some(session) = session {
        write_session(packet, session);
    }
}

pub fn player_info_game_mode(id: u128, game_mode: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::PLAYER_INFO_UPDATE)
        .u8(UPDATE_GAME_MODE)
        .varint(1)
        .uuid(id)
        .varint(game_mode)
        .finish()
}

pub fn player_info_latency(entries: &[(u128, i32)]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_INFO_UPDATE);
    packet.u8(UPDATE_LATENCY).varint(entries.len() as i32);
    for &(id, latency) in entries {
        packet.uuid(id).varint(latency);
    }
    packet.finish()
}

pub fn player_info_remove(ids: &[u128]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_INFO_REMOVE);
    packet.varint(ids.len() as i32);
    for &id in ids {
        packet.uuid(id);
    }
    packet.finish()
}

pub fn shows_hat(skin_parts: u8) -> bool {
    skin_parts & HAT_PART != 0
}

pub fn player_info_hat(id: u128, shown: bool) -> Vec<u8> {
    PacketWriter::new(clientbound::PLAYER_INFO_UPDATE)
        .u8(UPDATE_HAT)
        .varint(1)
        .uuid(id)
        .bool(shown)
        .finish()
}

pub fn set_default_spawn_position(
    dimension: &str,
    packed_position: i64,
    yaw: f32,
    pitch: f32,
) -> Result<Vec<u8>, EncodeError> {
    Ok(PacketWriter::new(clientbound::SET_DEFAULT_SPAWN_POSITION)
        .utf(dimension, MAX_STRING)?
        .i64(packed_position)
        .f32(yaw)
        .f32(pitch)
        .finish())
}

pub fn game_event(event: u8, value: f32) -> Vec<u8> {
    PacketWriter::new(clientbound::GAME_EVENT)
        .u8(event)
        .f32(value)
        .finish()
}

pub fn ticking_state(tick_rate: f32, frozen: bool) -> Vec<u8> {
    PacketWriter::new(clientbound::TICKING_STATE)
        .f32(tick_rate)
        .bool(frozen)
        .finish()
}

pub fn ticking_step(steps: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::TICKING_STEP)
        .varint(steps)
        .finish()
}

pub fn post_effects(ids: &[String]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::POST_EFFECTS);
    packet.varint(ids.len() as i32);
    for id in ids {
        packet.utf(id, crate::reader::MAX_STRING).expect("identifiers fit in a string");
    }
    packet.finish()
}

pub fn container_set_content(
    container: i32,
    state_id: i32,
    slot_count: usize,
    slots: &[u8],
    carried: &[u8],
) -> Vec<u8> {
    PacketWriter::new(clientbound::CONTAINER_SET_CONTENT)
        .varint(container)
        .varint(state_id)
        .varint(slot_count as i32)
        .bytes(slots)
        .bytes(carried)
        .finish()
}

pub fn set_health(health: f32, food: i32, saturation: f32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_HEALTH)
        .f32(health)
        .varint(food)
        .f32(saturation)
        .finish()
}

pub fn set_experience(progress: f32, level: i32, total: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_EXPERIENCE)
        .f32(progress)
        .varint(level)
        .varint(total)
        .finish()
}
