use rsa::PublicKey;
use rsa::pkcs8::DecodePublicKey;
use serde_json::Value;
use calcite_java::base64;

pub struct KeySet {
    pub property_keys: Vec<PublicKey>,
    pub profile_keys: Vec<PublicKey>,
}

pub enum KeySetProblem {
    Response(String),
    Malformed(String),
}

impl KeySet {
    pub fn parse(body: &str) -> Result<KeySet, KeySetProblem> {
        let response = KeyResponse::read(body)
            .map_err(|_| KeySetProblem::Response(format!("Failed to read value {body}")))?;
        Ok(KeySet {
            property_keys: parse_keys(response.property_keys)?,
            profile_keys: parse_keys(response.profile_keys)?,
        })
    }
}

struct KeyResponse {
    property_keys: Vec<Option<Vec<u8>>>,
    profile_keys: Vec<Option<Vec<u8>>>,
}

impl KeyResponse {
    fn read(body: &str) -> Result<KeyResponse, ()> {
        let Value::Object(response) = serde_json::from_str(body).map_err(|_| ())? else {
            return Err(());
        };
        Ok(KeyResponse {
            property_keys: key_list(response.get("profilePropertyKeys"))?,
            profile_keys: key_list(response.get("playerCertificateKeys"))?,
        })
    }
}

fn key_list(list: Option<&Value>) -> Result<Vec<Option<Vec<u8>>>, ()> {
    match list {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(entries)) => entries.iter().map(key_data).collect(),
        Some(_) => Err(()),
    }
}

fn key_data(entry: &Value) -> Result<Option<Vec<u8>>, ()> {
    let Value::Object(entry) = entry else {
        return Err(());
    };
    match entry.get("publicKey") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(encoded)) => base64::decode(encoded).map(Some).ok_or(()),
        Some(_) => Err(()),
    }
}

fn parse_keys(keys: Vec<Option<Vec<u8>>>) -> Result<Vec<PublicKey>, KeySetProblem> {
    keys.into_iter()
        .map(|key| {
            let key = key.ok_or_else(|| KeySetProblem::Malformed("java.lang.NullPointerException".to_owned()))?;
            PublicKey::from_public_key_der(&key).map_err(|_| {
                KeySetProblem::Malformed(
                    "java.lang.IllegalArgumentException: Invalid Minecraft Services public key!".to_owned(),
                )
            })
        })
        .collect()
}
