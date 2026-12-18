use super::{Protocol, XUID};
use aes::cipher::{KeyIvInit, StreamCipher};
use calcite_java_core::base64::{decode, encode};
use calcite_protocol::write_varint;
use p384::{
    PublicKey, SecretKey,
    ecdsa::{
        Signature, SigningKey, VerifyingKey,
        signature::{Signer, Verifier},
    },
    elliptic_curve::Generate,
    pkcs8::{DecodePublicKey, EncodePublicKey},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Error, Result};

pub const UUID: u128 = 0x7ac5546b22da451fb32a3ecdc978cda5;

pub(super) fn url(data: &[u8]) -> String {
    encode(data)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

fn unurl(data: &str) -> Result<Vec<u8>> {
    decode(&data.replace('-', "+").replace('_', "/"))
        .ok_or_else(|| Error::other("invalid JWS base64"))
}

fn sign(key: &SigningKey, public: &str, payload: Value, tamper: bool) -> Result<String> {
    let header = json!({"alg":"ES384","x5u":public});
    let input = format!(
        "{}.{}",
        url(header.to_string().as_bytes()),
        url(payload.to_string().as_bytes())
    );
    let signature: Signature = key.try_sign(input.as_bytes()).map_err(Error::other)?;
    let mut bytes = signature.to_bytes();
    if tamper {
        bytes[0] ^= 1;
    }
    Ok(format!("{input}.{}", url(&bytes)))
}

pub fn login(
    secret: &SecretKey,
    protocol: Protocol,
    name: &str,
    port: u16,
    tamper: bool,
) -> Result<Vec<u8>> {
    let key = SigningKey::from(secret);
    let public = encode(
        key.verifying_key()
            .to_public_key_der()
            .map_err(Error::other)?
            .as_bytes(),
    );
    let identity = format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        UUID >> 96,
        (UUID >> 80) as u16,
        (UUID >> 64) as u16,
        (UUID >> 48) as u16,
        UUID & 0xffffffffffff
    );
    let certificate = sign(
        &key,
        &public,
        json!({
            "identityPublicKey":public,"extraData":{"displayName":name,"XUID":XUID,"identity":identity}
        }),
        false,
    )?;
    let auth=json!({"AuthenticationType":2,"Certificate":json!({"chain":[certificate]}).to_string(),"Token":""}).to_string();
    let client = sign(
        &key,
        &public,
        json!({
            "ClientRandomId":UUID as i64,"DeviceId":identity,"DeviceModel":"PC","DeviceOS":7,
            "GameVersion":protocol.version(),"LanguageCode":"en_US","CurrentInputMode":1,"DefaultInputMode":1,
            "GuiScale":0,"UIProfile":0,"ServerAddress":format!("127.0.0.1:{port}"),
            "ThirdPartyName":name,"ThirdPartyNameOnly":false,"PlatformOnlineId":"","PlatformOfflineId":"",
            "SelfSignedId":identity,"SkinId":identity,"SkinImageWidth":64,"SkinImageHeight":64,
            "SkinData":encode(&[255;64*64*4]),"SkinResourcePatch":encode(br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#),
            "SkinGeometryData":"","SkinGeometryDataEngineVersion":"","SkinAnimationData":"",
            "CapeData":"","CapeId":"","CapeImageHeight":0,"CapeImageWidth":0,"CapeOnClassicSkin":false,
            "PremiumSkin":false,"PersonaSkin":false,"TrustedSkin":false,"AnimatedImageData":[],
            "PersonaPieces":[],"PieceTintColors":[],"ArmSize":"wide","SkinColor":"#ffffff"
        }),
        tamper,
    )?;
    let mut body = (protocol as i32).to_be_bytes().to_vec();
    write_varint(&mut body, (auth.len() + client.len() + 8) as i32);
    for part in [auth, client] {
        body.extend((part.len() as u32).to_le_bytes());
        body.extend(part.as_bytes());
    }
    Ok(body)
}

pub fn generate() -> Result<SecretKey> {
    SecretKey::try_generate().map_err(Error::other)
}

pub fn handshake(secret: &SecretKey, jwt: &str) -> Result<[u8; 32]> {
    let (input, signature) = jwt
        .rsplit_once('.')
        .ok_or_else(|| Error::other("missing handshake signature"))?;
    let (header, payload) = input
        .split_once('.')
        .ok_or_else(|| Error::other("missing handshake payload"))?;
    let header: Value = serde_json::from_slice(&unurl(header)?)?;
    if header["alg"] != "ES384" {
        return Err(Error::other("unexpected handshake algorithm"));
    }
    let der = header["x5u"]
        .as_str()
        .and_then(decode)
        .ok_or_else(|| Error::other("missing handshake key"))?;
    let public = PublicKey::from_public_key_der(&der).map_err(Error::other)?;
    let signature = Signature::from_slice(&unurl(signature)?).map_err(Error::other)?;
    VerifyingKey::from(&public)
        .verify(input.as_bytes(), &signature)
        .map_err(|_| Error::other("invalid server signature"))?;
    let payload: Value = serde_json::from_slice(&unurl(payload)?)?;
    let salt = payload["salt"]
        .as_str()
        .and_then(decode)
        .ok_or_else(|| Error::other("invalid handshake salt"))?;
    let shared = p384::ecdh::diffie_hellman(secret.to_nonzero_scalar(), public.as_affine());
    Ok(Sha256::new()
        .chain_update(salt)
        .chain_update(shared.raw_secret_bytes())
        .finalize()
        .into())
}

pub struct Stream {
    key: [u8; 32],
    counter: u64,
    cipher: ctr::Ctr128BE<aes::Aes256>,
}

impl Stream {
    pub fn new(key: [u8; 32]) -> Self {
        let mut iv = [0; 16];
        iv[..12].copy_from_slice(&key[..12]);
        iv[15] = 2;
        Self {
            key,
            counter: 0,
            cipher: ctr::Ctr128BE::new(&key.into(), &iv.into()),
        }
    }

    fn trailer(&mut self, body: &[u8]) -> [u8; 8] {
        let hash = Sha256::new()
            .chain_update(self.counter.to_le_bytes())
            .chain_update(body)
            .chain_update(self.key)
            .finalize();
        self.counter += 1;
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&hash[..8]);
        bytes
    }

    pub fn encrypt(&mut self, body: &mut Vec<u8>) {
        body.extend(self.trailer(body));
        self.cipher.apply_keystream(body);
    }

    pub fn decrypt<'a>(&mut self, body: &'a mut [u8]) -> Result<&'a [u8]> {
        if body.len() < 9 {
            return Err(Error::other("short encrypted batch"));
        }
        self.cipher.apply_keystream(body);
        let (plain, tag) = body.split_at(body.len() - 8);
        if tag != self.trailer(plain) {
            return Err(Error::other("invalid Bedrock batch trailer"));
        }
        Ok(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify(jwt: &str, key: &VerifyingKey) -> bool {
        let (input, signature) = jwt.rsplit_once('.').unwrap();
        let signature = Signature::from_slice(&unurl(signature).unwrap()).unwrap();
        key.verify(input.as_bytes(), &signature).is_ok()
    }

    #[test]
    fn self_signed_login_tampers_only_the_client_signature() {
        let key = generate().unwrap();
        let verifier = VerifyingKey::from(&key.public_key());
        for protocol in [Protocol::V2193, Protocol::V2259] {
            for tamper in [false, true] {
                let packet = login(&key, protocol, "Test", 19132, tamper).unwrap();
                let mut reader = calcite_protocol::Reader::new(&packet);
                assert_eq!(reader.i32().unwrap(), protocol as i32);
                let mut payload = reader.byte_array(1 << 20).unwrap();
                assert_eq!(reader.remaining(), 0);
                let mut field = || {
                    let len =
                        u32::from_le_bytes(payload.split_off(..4).unwrap().try_into().unwrap())
                            as usize;
                    std::str::from_utf8(payload.split_off(..len).unwrap()).unwrap()
                };
                let auth: Value = serde_json::from_str(field()).unwrap();
                assert_eq!(auth["AuthenticationType"], 2);
                let certificate: Value =
                    serde_json::from_str(auth["Certificate"].as_str().unwrap()).unwrap();
                let chain = certificate["chain"][0].as_str().unwrap();
                assert!(verify(chain, &verifier));
                let identity: Value =
                    serde_json::from_slice(&unurl(chain.split('.').nth(1).unwrap()).unwrap())
                        .unwrap();
                assert_eq!(identity["extraData"]["XUID"], XUID);
                assert_eq!(identity["extraData"]["displayName"], "Test");
                let client = field();
                assert_eq!(verify(client, &verifier), !tamper);
                let data: Value =
                    serde_json::from_slice(&unurl(client.split('.').nth(1).unwrap()).unwrap())
                        .unwrap();
                assert_eq!(data["GameVersion"], protocol.version());
                assert!(payload.is_empty());
            }
        }
    }
}

fn fingerprints(sdp:&str)->Result<Value>{
    let digest=sdp.lines().find_map(|s|s.strip_prefix("a=fingerprint:sha-256 ")).ok_or_else(||Error::other("missing SDP fingerprint"))?;
    Ok(json!({"fingerprint":[{"algorithm":"sha-256","digest":digest}]}))
}

pub(crate) fn offer(secret:&SecretKey,sdp:&str,name:&str)->Result<String>{
    let key=SigningKey::from(secret);
    let public=encode(key.verifying_key().to_public_key_der().map_err(Error::other)?.as_bytes());
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(Error::other)?.as_secs();
    let token=sign(&key,&public,json!({"xid":XUID,"xname":name,"cpk":public,"iat":now,"exp":now+300}),false)?;
    let proof=sign(&key,&public,fingerprints(sdp)?,false)?;
    let (header,rest)=proof.split_once('.').unwrap();
    let signature=rest.split_once('.').unwrap().1;
    let assertion=json!({"token":token,"fingerprints":format!("{header}..{signature}")});
    let identity=json!({"idp":{"domain":"localhost","protocol":"default"},"assertion":assertion.to_string()});
    let encoded=encode(identity.to_string().as_bytes());
    Ok(sdp.replacen("m=application",&format!("a=identity:{encoded}\r\nm=application"),1))
}

pub(crate) fn verify_answer(sdp:&str)->Result<()>{
    let invalid=||Error::other("invalid server SDP identity");
    let raw=sdp.lines().find_map(|s|s.strip_prefix("a=identity:")).and_then(decode).ok_or_else(invalid)?;
    let identity:Value=serde_json::from_slice(&raw)?;
    let assertion:Value=serde_json::from_str(identity["assertion"].as_str().ok_or_else(invalid)?)?;
    let token=assertion["token"].as_str().ok_or_else(invalid)?;
    let claims:Value=serde_json::from_slice(&unurl(token.split('.').nth(1).ok_or_else(invalid)?)?)?;
    let der=claims["cpk"].as_str().and_then(decode).ok_or_else(invalid)?;
    let key=VerifyingKey::from_public_key_der(&der).map_err(Error::other)?;
    let (header,signature)=assertion["fingerprints"].as_str().and_then(|s|s.split_once("..")).ok_or_else(invalid)?;
    let proof=format!("{header}.{}.{signature}",url(fingerprints(sdp)?.to_string().as_bytes()));
    for jwt in [token,&proof]{
        let (data,signature)=jwt.rsplit_once('.').ok_or_else(invalid)?;
        let header:Value=serde_json::from_slice(&unurl(data.split_once('.').ok_or_else(invalid)?.0)?)?;
        if header["alg"]!="ES384"{return Err(invalid());}
        key.verify(data.as_bytes(),&Signature::from_slice(&unurl(signature)?).map_err(Error::other)?).map_err(|_|invalid())?;
    }
    Ok(())
}
