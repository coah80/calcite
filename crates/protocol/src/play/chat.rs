use rsa::pkcs1::{ALGORITHM_OID, RsaPublicKeyRef};
use rsa::pkcs8::EncodePublicKey;
use rsa::pkcs8::der::Decode;
use rsa::pkcs8::der::asn1::Null;
use rsa::pkcs8::spki::SubjectPublicKeyInfoRef;
use rsa::{BoxedUint, PublicKey};
use calcite_data::packets::play::{clientbound, serverbound};
use calcite_nbt::Tag;

use super::Serverbound;
use crate::reader::{DecodeError, MAX_STRING, Reader};
use crate::writer::{EncodeError, PacketWriter};

pub const SIGNATURE_BYTES: usize = 256;
const KEY_BITS: std::ops::RangeInclusive<usize> = 512..=4096;
const MAX_MESSAGE: usize = 256;
const ACKNOWLEDGED_BYTES: usize = 3;
const MAX_ARGUMENT_SIGNATURES: usize = 8;
const MAX_ARGUMENT_NAME: usize = 16;
const MAX_PUBLIC_KEY: usize = 512;
const MAX_KEY_SIGNATURE: usize = 4096;
const PASS_THROUGH: i32 = 0;
const FULLY_FILTERED: i32 = 1;
const PARTIALLY_FILTERED: i32 = 2;
const WORD_BITS: usize = 64;
const HASH: u16 = b'#' as u16;

pub type Signature = Box<[u8; SIGNATURE_BYTES]>;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FilterMask {
    #[default]
    PassThrough,
    FullyFiltered,
    PartiallyFiltered(Vec<u64>),
}

impl FilterMask {
    pub fn of(indices: &[usize]) -> FilterMask {
        let mut words = Vec::new();
        for &index in indices {
            let word = index / WORD_BITS;
            if words.len() <= word {
                words.resize(word + 1, 0);
            }
            words[word] |= 1 << (index % WORD_BITS);
        }
        FilterMask::PartiallyFiltered(words)
    }

    pub fn is_empty(&self) -> bool {
        *self == FilterMask::PassThrough
    }

    pub fn is_fully_filtered(&self) -> bool {
        *self == FilterMask::FullyFiltered
    }

    pub fn apply(&self, text: &str) -> Option<String> {
        match self {
            FilterMask::PassThrough => Some(text.to_owned()),
            FilterMask::FullyFiltered => None,
            FilterMask::PartiallyFiltered(words) => {
                let mut units: Vec<u16> = text.encode_utf16().collect();
                for (index, unit) in units.iter_mut().enumerate() {
                    if words.get(index / WORD_BITS).is_some_and(|word| word >> (index % WORD_BITS) & 1 == 1) {
                        *unit = HASH;
                    }
                }
                Some(String::from_utf16_lossy(&units))
            }
        }
    }

    fn write(&self, packet: &mut PacketWriter) {
        match self {
            FilterMask::PassThrough => {
                packet.varint(PASS_THROUGH);
            }
            FilterMask::FullyFiltered => {
                packet.varint(FULLY_FILTERED);
            }
            FilterMask::PartiallyFiltered(words) => {
                let mut bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
                while bytes.last() == Some(&0) {
                    bytes.pop();
                }
                packet.varint(PARTIALLY_FILTERED).varint(bytes.len() as i32).bytes(&bytes);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSeenUpdate {
    pub offset: i32,
    pub acknowledged: u32,
    pub checksum: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub message: String,
    pub timestamp: i64,
    pub salt: i64,
    pub signature: Option<Signature>,
    pub last_seen: LastSeenUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedCommand {
    pub command: String,
    pub timestamp: i64,
    pub salt: i64,
    pub arguments: Vec<(String, Signature)>,
    pub last_seen: LastSeenUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSession {
    pub session_id: u128,
    pub expires_at: i64,
    pub public_key: PublicKey,
    pub key_signature: Vec<u8>,
}

pub enum PackedSignature<'a> {
    Cached(i32),
    Full(&'a [u8; SIGNATURE_BYTES]),
}

pub struct PlayerChat<'a> {
    pub global_index: i32,
    pub sender: u128,
    pub index: i32,
    pub signature: Option<&'a [u8; SIGNATURE_BYTES]>,
    pub content: &'a str,
    pub timestamp: i64,
    pub salt: i64,
    pub last_seen: &'a [PackedSignature<'a>],
    pub unsigned_content: Option<&'a Tag>,
    pub filter_mask: &'a FilterMask,
    pub chat_type: &'a BoundChatType<'a>,
}

pub struct BoundChatType<'a> {
    pub chat_type: Option<i32>,
    pub name: &'a Tag,
    pub target_name: Option<&'a Tag>,
}

pub(super) fn read_chat(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::Chat(ChatMessage {
        message: reader.utf(MAX_MESSAGE)?,
        timestamp: reader.i64()?,
        salt: reader.i64()?,
        signature: if reader.bool()? {
            Some(read_signature(reader)?)
        } else {
            None
        },
        last_seen: read_last_seen(reader)?,
    }))
}

pub(super) fn read_signed_command(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let command = reader.utf(MAX_STRING)?;
    let timestamp = reader.i64()?;
    let salt = reader.i64()?;
    let count = reader.length(MAX_ARGUMENT_SIGNATURES)?;
    let mut arguments = Vec::with_capacity(count);
    for _ in 0..count {
        arguments.push((reader.utf(MAX_ARGUMENT_NAME)?, read_signature(reader)?));
    }
    Ok(Serverbound::ChatCommandSigned(SignedCommand {
        command,
        timestamp,
        salt,
        arguments,
        last_seen: read_last_seen(reader)?,
    }))
}

pub(super) fn read_session(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::ChatSessionUpdate(ChatSession {
        session_id: reader.uuid()?,
        expires_at: reader.i64()?,
        public_key: public_key(reader.byte_array(MAX_PUBLIC_KEY)?).ok_or(DecodeError::BadPublicKey)?,
        key_signature: reader.byte_array(MAX_KEY_SIGNATURE)?.to_vec(),
    }))
}

fn read_signature(reader: &mut Reader) -> Result<Signature, DecodeError> {
    let bytes: [u8; SIGNATURE_BYTES] = reader
        .bytes(SIGNATURE_BYTES)?
        .try_into()
        .expect("bytes returns exactly the requested length");
    Ok(Box::new(bytes))
}

fn read_last_seen(reader: &mut Reader) -> Result<LastSeenUpdate, DecodeError> {
    let offset = reader.varint()?;
    let bits = reader.bytes(ACKNOWLEDGED_BYTES)?;
    let acknowledged = bits
        .iter()
        .enumerate()
        .fold(0, |packed, (index, byte)| packed | u32::from(*byte) << (index * 8));
    Ok(LastSeenUpdate {
        offset,
        acknowledged,
        checksum: reader.i8()?,
    })
}

pub fn player_chat(chat: &PlayerChat) -> Result<Vec<u8>, EncodeError> {
    let mut packet = PacketWriter::new(clientbound::PLAYER_CHAT);
    packet
        .varint(chat.global_index)
        .uuid(chat.sender)
        .varint(chat.index)
        .bool(chat.signature.is_some());
    if let Some(signature) = chat.signature {
        packet.bytes(signature);
    }
    packet
        .utf(chat.content, MAX_MESSAGE)?
        .i64(chat.timestamp)
        .i64(chat.salt)
        .varint(chat.last_seen.len() as i32);
    for entry in chat.last_seen {
        match entry {
            PackedSignature::Cached(id) => packet.varint(id + 1),
            PackedSignature::Full(signature) => packet.varint(0).bytes(*signature),
        };
    }
    packet.bool(chat.unsigned_content.is_some());
    if let Some(content) = chat.unsigned_content {
        packet.nbt(content);
    }
    chat.filter_mask.write(&mut packet);
    write_bound(&mut packet, chat.chat_type);
    Ok(packet.finish())
}

pub fn disguised_chat(content: &Tag, chat_type: &BoundChatType) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::DISGUISED_CHAT);
    packet.nbt(content);
    write_bound(&mut packet, chat_type);
    packet.finish()
}

fn write_bound(packet: &mut PacketWriter, chat_type: &BoundChatType) {
    if let Some(id) = chat_type.chat_type {
        packet.varint(id + 1);
    } else {
        packet.varint(0);
        for _ in 0..2 {
            packet.utf("%s", 32767).expect("static chat format")
                .varint(1).varint(2).nbt(&Tag::Compound(Default::default()));
        }
    }
    packet
        .nbt(chat_type.name)
        .bool(chat_type.target_name.is_some());
    if let Some(target) = chat_type.target_name {
        packet.nbt(target);
    }
}

pub fn chat(message: &ChatMessage) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::CHAT);
    packet
        .utf(&message.message, MAX_MESSAGE)
        .expect("test messages fit")
        .i64(message.timestamp)
        .i64(message.salt)
        .bool(message.signature.is_some());
    if let Some(signature) = &message.signature {
        packet.bytes(signature.as_slice());
    }
    write_last_seen(&mut packet, &message.last_seen);
    packet.finish()
}

pub fn chat_command(command: &str) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::CHAT_COMMAND);
    packet.utf(command, MAX_STRING).expect("test commands fit");
    packet.finish()
}

pub fn chat_command_signed(command: &SignedCommand) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::CHAT_COMMAND_SIGNED);
    packet
        .utf(&command.command, MAX_STRING)
        .expect("test commands fit")
        .i64(command.timestamp)
        .i64(command.salt)
        .varint(command.arguments.len() as i32);
    for (name, signature) in &command.arguments {
        packet
            .utf(name, MAX_ARGUMENT_NAME)
            .expect("test argument names fit")
            .bytes(signature.as_slice());
    }
    write_last_seen(&mut packet, &command.last_seen);
    packet.finish()
}

fn public_key(der: &[u8]) -> Option<PublicKey> {
    let info = SubjectPublicKeyInfoRef::from_der(der).ok()?;
    if info.algorithm.oid != ALGORITHM_OID || info.algorithm.parameters_any().ok()? != Null.into() {
        return None;
    }
    let key = RsaPublicKeyRef::from_der(info.subject_public_key.as_bytes()?).ok()?;
    PublicKey::new_with_size_limits(big_number(key.modulus.as_bytes())?, big_number(key.public_exponent.as_bytes())?, KEY_BITS).ok()
}

fn big_number(bytes: &[u8]) -> Option<BoxedUint> {
    BoxedUint::from_be_slice(bytes, u32::try_from(bytes.len()).ok()?.checked_mul(8)?).ok()
}

pub fn encoded_key(key: &PublicKey) -> Vec<u8> {
    key.to_public_key_der()
        .expect("RSA public keys always encode")
        .into_vec()
}

pub fn write_session(packet: &mut PacketWriter, session: &ChatSession) {
    let public_key = encoded_key(&session.public_key);
    packet
        .uuid(session.session_id)
        .i64(session.expires_at)
        .varint(public_key.len() as i32)
        .bytes(&public_key)
        .varint(session.key_signature.len() as i32)
        .bytes(&session.key_signature);
}

pub fn chat_session_update(session: &ChatSession) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::CHAT_SESSION_UPDATE);
    write_session(&mut packet, session);
    packet.finish()
}

pub fn chat_ack(offset: i32) -> Vec<u8> {
    PacketWriter::new(serverbound::CHAT_ACK).varint(offset).finish()
}

fn write_last_seen(packet: &mut PacketWriter, update: &LastSeenUpdate) {
    packet.varint(update.offset);
    for index in 0..ACKNOWLEDGED_BYTES {
        packet.u8((update.acknowledged >> (index * 8)) as u8);
    }
    packet.u8(update.checksum as u8);
}
