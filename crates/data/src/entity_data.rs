use crate::generated::{ENTITY_DATA, ENTITY_LINEAGE};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DataDefault {
    Byte(u8),
    Int(i32),
    Long(i64),
    Float(f32),
    Bool(bool),
    Text(&'static str),
    Component(&'static str),
    Empty,
    Item(&'static str),
    Floats3([f32; 3]),
    Floats4([f32; 4]),
    BlockPos([i32; 3]),
    Id(i32),
    Holder(&'static str, &'static str),
    Opaque(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityDataSlot {
    pub owner: &'static str,
    pub field: &'static str,
    pub serializer: u8,
    pub serializer_name: &'static str,
    pub default: DataDefault,
}

pub fn entity_data_layout(entity_type: usize) -> &'static [EntityDataSlot] {
    ENTITY_DATA[entity_type]
}

pub fn entity_data_fields(owner: &str) -> Vec<(&'static str, u8, &'static str)> {
    let Some(layout) = ENTITY_DATA.iter().find(|layout| layout.iter().any(|slot| slot.owner == owner)) else {
        return Vec::new();
    };
    layout.iter().enumerate().filter_map(|(index, slot)| {
        (slot.owner == owner).then_some((slot.field, index as u8, slot.serializer_name))
    }).collect()
}

pub fn entity_lineage(entity_type: usize) -> &'static [&'static str] {
    ENTITY_LINEAGE[entity_type]
}

pub fn entity_class(entity_type: usize) -> &'static str {
    entity_lineage(entity_type)[0]
}

pub fn entity_is(entity_type: usize, class: &str) -> bool {
    entity_lineage(entity_type).contains(&class)
}
