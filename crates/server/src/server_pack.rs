use serde_json::Value;
use calcite_java::uuid::{name_uuid_from_bytes, uuid_from_string, uuid_to_string};
use calcite_nbt::Tag;

use crate::game::component::{Decoding, decode, encode};
use calcite_nbt::json_to_tag;
use crate::log;

const SHA1_LENGTH: usize = 40;
const SYNTAX_EXCEPTION: &str = "com.google.gson.JsonSyntaxException";

#[derive(Clone)]
pub struct ServerPack {
    pub id: u128,
    pub url: String,
    pub hash: String,
    pub required: bool,
    pub prompt: Option<Tag>,
}

#[derive(Clone)]
pub struct PackSettings {
    pub id: String,
    pub url: String,
    pub sha1: String,
    pub legacy_hash: Option<String>,
    pub required: bool,
    pub prompt: String,
}

pub fn server_pack(settings: &PackSettings, thread: &str) -> Option<ServerPack> {
    if settings.url.is_empty() {
        return None;
    }
    let legacy = settings.legacy_hash.as_deref().filter(|hash| !hash.is_empty());
    let hash = if !settings.sha1.is_empty() {
        if legacy.is_some() {
            log::warn_from(thread, "resource-pack-hash is deprecated and found along side resource-pack-sha1. resource-pack-hash will be ignored.");
        }
        settings.sha1.as_str()
    } else if let Some(legacy) = legacy {
        log::warn_from(thread, "resource-pack-hash is deprecated. Please use resource-pack-sha1 instead.");
        legacy
    } else {
        ""
    };
    if hash.is_empty() {
        log::warn_from(thread, "You specified a resource pack without providing a sha1 hash. Pack will be updated on the client only if you change the name of the pack.");
    } else if hash.len() != SHA1_LENGTH || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        log::warn_from(thread, "Invalid sha1 for resource-pack-sha1");
    }
    let prompt = prompt(&settings.prompt, thread);
    let id = if settings.id.is_empty() {
        let id = name_uuid_from_bytes(settings.url.as_bytes());
        log::warn_from(thread, &format!("resource-pack-id missing, using default of {}", uuid_to_string(id)));
        id
    } else {
        match uuid_from_string(&settings.id) {
            Some(id) => id,
            None => {
                log::warn_from(thread, &format!("Failed to parse '{}' into UUID", settings.id));
                return None;
            }
        }
    };
    Some(ServerPack { id, url: settings.url.clone(), hash: hash.to_owned(), required: settings.required, prompt })
}

fn prompt(text: &str, thread: &str) -> Option<Tag> {
    if text.is_empty() {
        return None;
    }
    let json: Value = match serde_json::from_str(text) {
        Ok(json) => json,
        Err(error) => {
            log::warn_from(thread, &format!("Failed to parse resource pack prompt '{text}'\n{SYNTAX_EXCEPTION}: {error}"));
            return None;
        }
    };
    match decode(&Decoding::new(), &json_to_tag(&json)).into_result() {
        Ok(component) => Some(encode(&component)),
        Err(message) => {
            log::warn_from(thread, &format!("Failed to parse resource pack prompt '{text}': {message}"));
            None
        }
    }
}
