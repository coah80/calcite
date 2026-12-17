use crate::writer::{EncodeError, PacketWriter};

const MAX_PROPERTIES: usize = 16;
const MAX_PROPERTY_NAME: usize = 64;
const MAX_PROPERTY_VALUE: usize = 32767;
const MAX_PROPERTY_SIGNATURE: usize = 1024;

pub use calcite_java::ProfileProperty as Property;

pub fn group_by_name(properties: Vec<Property>) -> Vec<Property> {
    let mut names: Vec<String> = Vec::new();
    for property in &properties {
        if !names.contains(&property.name) {
            names.push(property.name.clone());
        }
    }
    let mut grouped = properties;
    grouped.sort_by_key(|property| names.iter().position(|name| *name == property.name));
    grouped
}

pub fn write_properties(
    packet: &mut PacketWriter,
    properties: &[Property],
) -> Result<(), EncodeError> {
    if properties.len() > MAX_PROPERTIES {
        return Err(EncodeError::TooManyEntries);
    }
    packet.varint(properties.len() as i32);
    for property in properties {
        packet
            .utf(&property.name, MAX_PROPERTY_NAME)?
            .utf(&property.value, MAX_PROPERTY_VALUE)?
            .bool(property.signature.is_some());
        if let Some(signature) = &property.signature {
            packet.utf(signature, MAX_PROPERTY_SIGNATURE)?;
        }
    }
    Ok(())
}
