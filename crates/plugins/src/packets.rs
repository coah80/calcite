use crate::{Item, Message, ProfileProperty};

#[derive(Clone, Copy)]
pub struct PositionMoveRotation {
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub rotation: [f32; 2],
    pub relatives: i32,
}

pub enum EntityPacket {
    Add {
        id: i32,
        uuid: u128,
        kind: String,
        position: [f64; 3],
        motion: [f64; 3],
        rotation: [f32; 3],
        data: i32,
    },
    Block([i32;3],u16),
    Remove(Vec<i32>),
    Data(i32, Vec<(u8, MetadataValue)>),
    Map(crate::MapPacket),
    MoveRotate(i32, [i16;3], [i8;2], bool),
    Rotate(i32, i8, i8, bool),
    Head(i32, i8),
    Swing(i32, i32, Option<(i32,i32)>),
    Motion(i32, [f64; 3]),
    Teleport(i32, PositionMoveRotation, bool),
    Equipment(i32, Vec<(u8, Item)>),
    Attributes(i32, Vec<crate::Attribute>),
    Team { name:String, display:Message, prefix:Message, suffix:Message, visibility:i32, collision:i32,
        options:u8, color:Option<i32>, players:Option<Vec<String>> },
    RemoveTeam(String),
    TeamMembers(String, Vec<String>, bool),
    TabList(Message, Message),
    Objective(String, i32, calcite_protocol::play::ObjectiveDisplay),
    DisplayObjective(i32, String),
    Score(String, String, i32, Option<Message>, Option<calcite_protocol::play::NumberFormat>),
    ResetScore(String, Option<String>),
    Passengers(i32, Vec<i32>),
    PlayerInfo(u8, Vec<ProfileEntry>),
    PlayerRemove(Vec<u128>),
}

pub struct MetadataField {
    pub name: &'static str,
    pub index: u8,
    pub serializer: &'static str,
    pub default: MetadataValue,
}

pub enum MetadataValue {
    Arm(i32),
    Particles(Vec<(i32,Option<i32>)>),
    OptionalBlockPos(Option<i64>),
    OptionalUnsignedInt(Option<i32>),
    Byte(u8),
    Int(i32),
    Float(f32),
    Bool(bool),
    Text(String),
    Component(Message),
    Name(Option<Message>),
    Vector([f32;3]),
    Rotations([f32;3]),
    Rotation([f32;4]),
    Item(Item),
    Block(i32),
    Pose(i32),
}

pub struct ProfileEntry {
    pub uuid: u128,
    pub name: String,
    pub properties: Vec<ProfileProperty>,
    pub listed: bool,
    pub mode: i32,
    pub latency: i32,
    pub display_name: Option<Message>,
    pub order: i32,
    pub hat: bool,
}
