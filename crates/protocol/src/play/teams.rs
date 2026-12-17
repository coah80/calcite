use calcite_data::packets::play::clientbound;
use calcite_nbt::Tag;

use crate::reader::MAX_STRING;
use crate::writer::PacketWriter;

const ADD: u8 = 0;
const REMOVE: u8 = 1;
const CHANGE: u8 = 2;
const JOIN: u8 = 3;
const LEAVE: u8 = 4;
const SHORT_STRINGS: &str = "team and player names come from commands, which are shorter than packet strings";

pub struct TeamDisplay {
    pub display_name: Tag,
    pub prefix: Tag,
    pub suffix: Tag,
    pub name_tag_visibility: i32,
    pub collision_rule: i32,
    pub color: Option<i32>,
    pub options: u8,
}

pub fn add_team(name: &str, display: &TeamDisplay, players: &[&str]) -> Vec<u8> {
    let mut packet = team(name, ADD);
    parameters(&mut packet, display);
    player_list(&mut packet, players);
    packet.finish()
}

pub fn change_team(name: &str, display: &TeamDisplay) -> Vec<u8> {
    let mut packet = team(name, CHANGE);
    parameters(&mut packet, display);
    packet.finish()
}

pub fn remove_team(name: &str) -> Vec<u8> {
    team(name, REMOVE).finish()
}

pub fn join_team(name: &str, player: &str) -> Vec<u8> {
    team_members(name, &[player], true)
}

pub fn leave_team(name: &str, player: &str) -> Vec<u8> {
    team_members(name, &[player], false)
}

pub fn team_members(name: &str, players: &[&str], join: bool) -> Vec<u8> {
    let mut packet = team(name, if join { JOIN } else { LEAVE });
    player_list(&mut packet, players);
    packet.finish()
}

fn team(name: &str, method: u8) -> PacketWriter {
    let mut packet = PacketWriter::new(clientbound::SET_PLAYER_TEAM);
    packet.utf(name, MAX_STRING).expect(SHORT_STRINGS).u8(method);
    packet
}

fn parameters(packet: &mut PacketWriter, display: &TeamDisplay) {
    packet
        .nbt(&display.display_name)
        .nbt(&display.prefix)
        .nbt(&display.suffix)
        .varint(display.name_tag_visibility)
        .varint(display.collision_rule)
        .bool(display.color.is_some());
    if let Some(color) = display.color {
        packet.varint(color);
    }
    packet.u8(display.options);
}

fn player_list(packet: &mut PacketWriter, players: &[&str]) {
    packet.varint(players.len() as i32);
    for player in players {
        packet.utf(player, MAX_STRING).expect(SHORT_STRINGS);
    }
}
