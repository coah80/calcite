use std::collections::{HashMap, HashSet};

use calcite_protocol::custom_payload::{ModProperties, Payload};

const MAX_PROPERTY_STORAGE: usize = 8_388_608;
const MAX_MOD_PROPERTIES: usize = 262_144;

#[derive(Default)]
pub struct ClientDebugInfo {
    brand: Option<String>,
    property_storage: usize,
    mod_properties: Option<HashMap<(String, String), String>>,
}

impl ClientDebugInfo {
    pub fn receive(&mut self, payload: &Payload) -> Result<(), PayloadFailure> {
        match payload {
            Payload::Brand(brand) => self.set_brand(brand).map_err(|exception| PayloadFailure::new(&format!("BrandPayload[brand={brand}]"), exception)),
            Payload::ModList(entries) => self.append_mod_info(entries).map_err(|exception| PayloadFailure::new(&describe_mod_list(entries), exception)),
            Payload::Plugin { .. } => Ok(()),
        }
    }

    fn set_brand(&mut self, brand: &str) -> Result<(), String> {
        if let Some(previous) = &self.brand {
            return Err(format!("java.lang.IllegalStateException: Brand already set to {previous}"));
        }
        self.brand = Some(brand.to_owned());
        Ok(())
    }

    fn append_mod_info(&mut self, entries: &[(String, ModProperties)]) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        let properties = self.mod_properties.get_or_insert_with(HashMap::new);
        for (module, map) in entries {
            for (property, value) in map {
                if properties.len() >= MAX_MOD_PROPERTIES {
                    return Err("java.lang.IllegalStateException: Max number of mod properties reached".to_owned());
                }
                let cost = module.len() + property.len() - 2 + value.encode_utf16().count();
                if self.property_storage + cost > MAX_PROPERTY_STORAGE {
                    return Err("java.lang.IllegalStateException: Max property storage quota reached".to_owned());
                }
                self.property_storage += cost;
                if let Some(previous) = properties.insert((module.clone(), property.clone()), value.clone()) {
                    return Err(format!(
                        "java.lang.IllegalStateException: Duplicate mod property: {module}/{property}, old: {previous}, new: {value}"
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn print(&self) -> String {
        if self.brand.is_none() && self.mod_properties.is_none() {
            return "none".to_owned();
        }
        let brand = self.brand.as_deref().unwrap_or("<unknown>");
        let mods = self.mod_properties.as_ref().map_or(0, |properties| properties.keys().map(|(module, _)| module).collect::<HashSet<_>>().len());
        format!("{brand}({mods} mods)")
    }
}

pub struct PayloadFailure {
    pub packet: String,
    pub exception: String,
}

impl PayloadFailure {
    fn new(payload: &str, exception: String) -> PayloadFailure {
        PayloadFailure { packet: format!("ServerboundCustomPayloadPacket[payload={payload}]"), exception }
    }
}

fn describe_mod_list(entries: &[(String, ModProperties)]) -> String {
    let entries: Vec<String> = entries
        .iter()
        .map(|(module, properties)| {
            let properties: Vec<String> = properties.iter().map(|(property, value)| format!("{property}={value}")).collect();
            format!("{module}=PropertyMap[properties={{{}}}]", properties.join(", "))
        })
        .collect();
    format!("ModListPayload[entries={{{}}}]", entries.join(", "))
}
