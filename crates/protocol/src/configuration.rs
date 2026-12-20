use calcite_data::packets::configuration::{clientbound, serverbound};
use calcite_data::TagSet;
use calcite_nbt::{Accounter, Tag};

use crate::component::Component;
use crate::cookie;
use crate::custom_payload::{self, BRAND_CHANNEL, Payload};
use crate::inbound::{self, PacketError, Table};
use crate::reader::{DecodeError, MAX_STRING, Reader};
use crate::writer::{EncodeError, write_utf, write_varint};

const MAX_LANGUAGE_LENGTH: usize = 16;
const MAX_KNOWN_PACKS: usize = 64;
const MAX_CLICK_PAYLOAD: usize = 65536;
const CLICK_PAYLOAD_QUOTA: u64 = 32768;
const CLICK_PAYLOAD_DEPTH: u32 = 16;
const RESOURCE_PACK_ACTIONS: i32 = 8;
const CHAT_VISIBILITIES: i32 = 3;
const PARTICLE_STATUSES: i32 = 3;
const MAX_PACK_HASH: usize = 40;
const BUG_REPORT_LINK: i32 = 0;

const TABLE: Table = Table {
    state: "configuration",
    packets: &serverbound::BY_ID,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInformation {
    pub language: String,
    pub view_distance: i8,
    pub chat_visibility: i32,
    pub chat_colors: bool,
    pub model_customisation: u8,
    pub main_hand: i32,
    pub text_filtering: bool,
    pub allows_listing: bool,
    pub particle_status: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPack {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Serverbound {
    ClientInformation(ClientInformation),
    CookieResponse,
    CustomPayload(Payload),
    FinishConfiguration,
    KeepAlive(i64),
    Pong,
    ResourcePack { id: u128, action: i32 },
    SelectKnownPacks(Vec<KnownPack>),
    CustomClickAction,
    AcceptCodeOfConduct,
}

impl Serverbound {
    pub fn decode(body: &[u8]) -> Result<Serverbound, PacketError> {
        inbound::decode(body, &TABLE, |id, reader| match id {
            serverbound::CLIENT_INFORMATION => Ok(Serverbound::ClientInformation(
                read_client_information(reader)?,
            )),
            serverbound::COOKIE_RESPONSE => {
                cookie::read_response(reader)?;
                Ok(Serverbound::CookieResponse)
            }
            serverbound::CUSTOM_PAYLOAD => Ok(Serverbound::CustomPayload(custom_payload::read(reader)?)),
            serverbound::FINISH_CONFIGURATION => Ok(Serverbound::FinishConfiguration),
            serverbound::KEEP_ALIVE => Ok(Serverbound::KeepAlive(reader.i64()?)),
            serverbound::PONG => {
                reader.i32()?;
                Ok(Serverbound::Pong)
            }
            serverbound::RESOURCE_PACK => {
                let (id, action) = read_resource_pack(reader)?;
                Ok(Serverbound::ResourcePack { id, action })
            }
            serverbound::SELECT_KNOWN_PACKS => {
                let count = reader.length(MAX_KNOWN_PACKS)?;
                let mut packs = Vec::with_capacity(count);
                for _ in 0..count {
                    packs.push(KnownPack {
                        namespace: reader.utf(MAX_STRING)?,
                        id: reader.utf(MAX_STRING)?,
                        version: reader.utf(MAX_STRING)?,
                    });
                }
                Ok(Serverbound::SelectKnownPacks(packs))
            }
            serverbound::CUSTOM_CLICK_ACTION => {
                reader.identifier()?;
                read_click_payload(reader)?;
                Ok(Serverbound::CustomClickAction)
            }
            serverbound::ACCEPT_CODE_OF_CONDUCT => Ok(Serverbound::AcceptCodeOfConduct),
            _ => Err(DecodeError::UnknownPacket(id)),
        })
    }
}

pub(crate) fn read_client_information(
    reader: &mut Reader,
) -> Result<ClientInformation, DecodeError> {
    Ok(ClientInformation {
        language: reader.utf(MAX_LANGUAGE_LENGTH)?,
        view_distance: reader.i8()?,
        chat_visibility: reader.varint()?.rem_euclid(CHAT_VISIBILITIES),
        chat_colors: reader.bool()?,
        model_customisation: reader.u8()?,
        main_hand: match reader.varint()? {
            1 => 1,
            _ => 0,
        },
        text_filtering: reader.bool()?,
        allows_listing: reader.bool()?,
        particle_status: reader.varint()?.rem_euclid(PARTICLE_STATUSES),
    })
}

pub(crate) fn read_resource_pack(reader: &mut Reader) -> Result<(u128, i32), DecodeError> {
    let id = reader.uuid()?;
    let action = reader.varint()?;
    if !(0..RESOURCE_PACK_ACTIONS).contains(&action) {
        return Err(DecodeError::BadEnum);
    }
    Ok((id, action))
}

pub(crate) fn read_click_payload(reader: &mut Reader) -> Result<Option<Tag>, DecodeError> {
    let size = reader.varint()?;
    if i64::from(size) > MAX_CLICK_PAYLOAD as i64 {
        return Err(DecodeError::TooLarge);
    }
    let size = usize::try_from(size).map_err(|_| DecodeError::NegativeLength)?;
    let payload = reader.bytes(size)?;
    let mut accounter = Accounter::with_max_depth(CLICK_PAYLOAD_QUOTA, CLICK_PAYLOAD_DEPTH);
    calcite_nbt::read_any(payload, &mut accounter).map_err(|_| DecodeError::BadNbt)
}

pub fn client_information(information: &ClientInformation) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(32);
    write_varint(&mut out, serverbound::CLIENT_INFORMATION);
    write_utf(&mut out, &information.language, MAX_LANGUAGE_LENGTH)?;
    out.push(information.view_distance as u8);
    write_varint(&mut out, information.chat_visibility);
    out.push(u8::from(information.chat_colors));
    out.push(information.model_customisation);
    write_varint(&mut out, information.main_hand);
    out.push(u8::from(information.text_filtering));
    out.push(u8::from(information.allows_listing));
    write_varint(&mut out, information.particle_status);
    Ok(out)
}

pub fn select_known_packs_reply(packs: &[KnownPack]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, serverbound::SELECT_KNOWN_PACKS);
    write_known_packs(&mut out, packs)?;
    Ok(out)
}

pub fn brand(brand: &str) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(brand.len() + 20);
    write_varint(&mut out, clientbound::CUSTOM_PAYLOAD);
    write_utf(&mut out, BRAND_CHANNEL, MAX_STRING)?;
    write_utf(&mut out, brand, MAX_STRING)?;
    Ok(out)
}

pub fn update_enabled_features(features: &[&str]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::UPDATE_ENABLED_FEATURES);
    write_varint(&mut out, features.len() as i32);
    for feature in features {
        write_utf(&mut out, feature, MAX_STRING)?;
    }
    Ok(out)
}

pub fn select_known_packs(packs: &[KnownPack]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::SELECT_KNOWN_PACKS);
    write_known_packs(&mut out, packs)?;
    Ok(out)
}

fn write_known_packs(out: &mut Vec<u8>, packs: &[KnownPack]) -> Result<(), EncodeError> {
    write_varint(out, packs.len() as i32);
    for pack in packs {
        write_utf(out, &pack.namespace, MAX_STRING)?;
        write_utf(out, &pack.id, MAX_STRING)?;
        write_utf(out, &pack.version, MAX_STRING)?;
    }
    Ok(())
}

pub fn registry_data(name: &str, entries: &[(String, Option<Tag>)]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::REGISTRY_DATA);
    write_utf(&mut out, name, MAX_STRING)?;
    write_varint(&mut out, entries.len() as i32);
    for (entry, data) in entries {
        write_utf(&mut out, entry, MAX_STRING)?;
        out.push(u8::from(data.is_some()));
        if let Some(data) = data {
            calcite_nbt::write_any(Some(data), &mut out);
        }
    }
    Ok(out)
}

pub fn update_tags(tags: &TagSet) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::UPDATE_TAGS);
    let networked = tags.networked();
    write_varint(&mut out, networked.len() as i32);
    for registry in networked {
        write_utf(&mut out, registry.registry, MAX_STRING)?;
        write_varint(&mut out, registry.tags.len() as i32);
        for tag in &registry.tags {
            write_utf(&mut out, &tag.name, MAX_STRING)?;
            write_varint(&mut out, tag.entries.len() as i32);
            for &entry in &tag.entries {
                write_varint(&mut out, entry as i32);
            }
        }
    }
    Ok(out)
}

pub fn keep_alive(id: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(9);
    write_varint(&mut out, clientbound::KEEP_ALIVE);
    out.extend_from_slice(&id.to_be_bytes());
    out
}

pub fn keep_alive_reply(id: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(9);
    write_varint(&mut out, serverbound::KEEP_ALIVE);
    out.extend_from_slice(&id.to_be_bytes());
    out
}

pub fn finish_configuration() -> Vec<u8> {
    let mut out = Vec::with_capacity(1);
    write_varint(&mut out, clientbound::FINISH_CONFIGURATION);
    out
}

pub fn finish_configuration_reply() -> Vec<u8> {
    let mut out = Vec::with_capacity(1);
    write_varint(&mut out, serverbound::FINISH_CONFIGURATION);
    out
}

pub fn disconnect(reason: &Component) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::DISCONNECT);
    calcite_nbt::write_any(Some(&reason.to_nbt()), &mut out);
    out
}

pub struct ResourcePackPush<'a> {
    pub id: u128,
    pub url: &'a str,
    pub hash: &'a str,
    pub required: bool,
    pub prompt: Option<&'a calcite_nbt::Tag>,
}

pub fn code_of_conduct(text: &str) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(text.len() + 4);
    write_varint(&mut out, clientbound::CODE_OF_CONDUCT);
    write_utf(&mut out, text, MAX_STRING)?;
    Ok(out)
}

pub fn resource_pack_push(push: &ResourcePackPush) -> Result<Vec<u8>, EncodeError> {
    encode_resource_pack_push(clientbound::RESOURCE_PACK_PUSH, push)
}

pub(crate) fn encode_resource_pack_push(packet: i32, push: &ResourcePackPush) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(24 + push.url.len() + push.hash.len());
    write_varint(&mut out, packet);
    out.extend_from_slice(&push.id.to_be_bytes());
    write_utf(&mut out, push.url, MAX_STRING)?;
    write_utf(&mut out, push.hash, MAX_PACK_HASH)?;
    out.push(u8::from(push.required));
    out.push(u8::from(push.prompt.is_some()));
    if let Some(prompt) = push.prompt {
        calcite_nbt::write_any(Some(prompt), &mut out);
    }
    Ok(out)
}

pub fn bug_report_link(link: &str) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_varint(&mut out, clientbound::SERVER_LINKS);
    write_varint(&mut out, 1);
    out.push(1);
    write_varint(&mut out, BUG_REPORT_LINK);
    write_utf(&mut out, link, MAX_STRING)?;
    Ok(out)
}
