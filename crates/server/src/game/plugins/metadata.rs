use calcite_data::{DataDefault,entity_data_layout};
use calcite_plugins::{Item,MetadataField,MetadataValue};

pub(super) fn layout(entity:usize)->Vec<MetadataField>{
    entity_data_layout(entity).iter().enumerate().filter_map(|(index,slot)|{
        let default=match (slot.serializer_name,slot.default){
            (_,DataDefault::Byte(value))=>MetadataValue::Byte(value),
            (_,DataDefault::Int(value))=>MetadataValue::Int(value),
            (_,DataDefault::Bool(value))=>MetadataValue::Bool(value),
            (_,DataDefault::Float(value))=>MetadataValue::Float(value),
            ("STRING",DataDefault::Text(value))=>MetadataValue::Text(value.to_owned()),
            ("POSE",DataDefault::Id(value))=>MetadataValue::Pose(value),
            ("HUMANOID_ARM",DataDefault::Id(value))=>MetadataValue::Arm(value),
            ("ITEM_STACK",DataDefault::Empty)=>MetadataValue::Item(Item::empty()),
            ("PARTICLES",DataDefault::Empty)=>MetadataValue::Particles(Vec::new()),
            ("OPTIONAL_BLOCK_POS",DataDefault::Empty)=>MetadataValue::OptionalBlockPos(None),
            ("OPTIONAL_UNSIGNED_INT",DataDefault::Empty)=>MetadataValue::OptionalUnsignedInt(None),
            ("OPTIONAL_COMPONENT",DataDefault::Empty)=>MetadataValue::Name(None),
            ("VECTOR3",DataDefault::Floats3(value))=>MetadataValue::Vector(value),
            ("ROTATIONS",DataDefault::Floats3(value))=>MetadataValue::Rotations(value),
            ("QUATERNION",DataDefault::Floats4(value))=>MetadataValue::Rotation(value),
            _=>return None,
        };
        Some(MetadataField{name:slot.field,index:index as u8,serializer:slot.serializer_name,default})
    }).collect()
}
