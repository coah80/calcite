use calcite_data::data_serializers;
use calcite_items::ItemStack;
use calcite_java::mth::pack_degrees;
use calcite_plugins::{EntityPacket, Item, MetadataValue, message_tag};
use calcite_protocol::play::{self, EntityValue};

use super::{Game, send};

fn item_bytes(item: &Item) -> Option<Vec<u8>> {
    let stack = item.stack();
    if stack.is_none() && !item.is_empty() { return None; }
    let mut bytes = Vec::new();
    ItemStack::write_optional(stack.as_ref(), &mut bytes);
    Some(bytes)
}

fn metadata(value: MetadataValue) -> Option<EntityValue> {
    Some(match value {
        MetadataValue::Arm(v)=>EntityValue::Id(i32::from(data_serializers::HUMANOID_ARM),v),
        MetadataValue::Particles(entries)=>EntityValue::Particles(entries.into_iter().map(|(kind,color)|play::Particle{kind,color}).collect()),
        MetadataValue::OptionalBlockPos(pos)=>match pos {
            Some(pos)=>EntityValue::PresentBlockPos(i32::from(data_serializers::OPTIONAL_BLOCK_POS),pos),
            None=>EntityValue::Empty(i32::from(data_serializers::OPTIONAL_BLOCK_POS)),
        },
        MetadataValue::OptionalUnsignedInt(value)=>EntityValue::Id(i32::from(data_serializers::OPTIONAL_UNSIGNED_INT),match value {
            Some(n) if n>=0=>n.checked_add(1)?,
            Some(_)=>return None,
            None=>0,
        }),
        MetadataValue::Byte(v) => EntityValue::Byte(v),
        MetadataValue::Int(v) => EntityValue::Int(v),
        MetadataValue::Float(v) => EntityValue::Float(v),
        MetadataValue::Bool(v) => EntityValue::Bool(v),
        MetadataValue::Text(v) => EntityValue::Text(i32::from(data_serializers::STRING), v),
        MetadataValue::Component(v) => EntityValue::Component(i32::from(data_serializers::COMPONENT), message_tag(&v)),
        MetadataValue::Name(v) => EntityValue::Name(v.as_ref().map(message_tag)),
        MetadataValue::Vector(v) => EntityValue::Floats3(i32::from(data_serializers::VECTOR3), v),
        MetadataValue::Rotations(v) => EntityValue::Floats3(i32::from(data_serializers::ROTATIONS), v),
        MetadataValue::Rotation(v) => EntityValue::Floats4(i32::from(data_serializers::QUATERNION), v),
        MetadataValue::Item(v) => EntityValue::Item(item_bytes(&v)?),
        MetadataValue::Block(v) => EntityValue::BlockState(v),
        MetadataValue::Pose(v) => EntityValue::Pose(v),
    })
}

pub(super) fn encode(packet: EntityPacket) -> Option<Vec<u8>> {
    Some(match packet {
        EntityPacket::Add { id, uuid, kind, position, motion, rotation, data } => {
            let entity_type = calcite_data::entry_id("minecraft:entity_type", &kind)? as i32;
            let [y_rot, x_rot, head] = rotation.map(pack_degrees);
            play::add_entity(&play::Spawned { id, uuid, entity_type, position, movement:motion, x_rot, y_rot, head, data })
        }
        EntityPacket::Block(pos,state)=>play::block_update(play::pack_position(pos),i32::from(state)),
        EntityPacket::Remove(ids) => play::remove_entities(&ids),
        EntityPacket::Map(packet) => super::maps::encode(packet)?,
        EntityPacket::Data(id, entries) => {
            let data = entries.into_iter().map(|(index, value)| Some((index, metadata(value)?))).collect::<Option<Vec<_>>>()?;
            let values = data.iter().map(|(index, value)| (*index, value)).collect::<Vec<_>>();
            play::set_entity_values(id, &values)
        }
        EntityPacket::Swing(id,hand,animation)=>{
            let default=crate::game::play::SwingAnimation::DEFAULT;
            let (kind,duration)=animation.unwrap_or((default.kind as i32,default.duration));
            play::swing_animation(id,hand,kind,duration)
        }
        EntityPacket::Head(id, angle) => play::rotate_head(id, angle),
        EntityPacket::MoveRotate(id,delta,rotation,ground) => play::move_entity_pos_rot(id,&play::Delta::Linear(delta),rotation,ground),
        EntityPacket::Rotate(id,yaw,pitch,ground) => play::move_entity_rot(id,[yaw,pitch],ground),
        EntityPacket::Motion(id,delta) => play::set_entity_motion(id,delta),
        EntityPacket::Teleport(id,change,ground) => play::teleport_entity(id,change.position,change.motion,change.rotation,change.relatives,ground),
        EntityPacket::Equipment(id,items) => {
            let entries = items.iter().map(|(slot,item)| Some((*slot,item_bytes(item)?))).collect::<Option<Vec<_>>>()?;
            if entries.is_empty() { return None; }
            play::set_equipment(id, &entries)
        }
        EntityPacket::Attributes(id, values) => crate::game::play::attributes::encode_attributes(
            id, values.iter().map(|value| (value.id, value.base, value.modifiers.as_slice()))
        )?,
        EntityPacket::Team { name,display,prefix,suffix,visibility,collision,options,color,players } => {
            let data=play::TeamDisplay {
                display_name:message_tag(&display), prefix:message_tag(&prefix), suffix:message_tag(&suffix),
                name_tag_visibility:visibility, collision_rule:collision, color, options,
            };
            if let Some(players)=players {
                let names=players.iter().map(String::as_str).collect::<Vec<_>>();
                play::add_team(&name,&data,&names)
            }else{play::change_team(&name,&data)}
        }
        EntityPacket::RemoveTeam(name) => play::remove_team(&name),
        EntityPacket::TeamMembers(name, players, join) => {
            let names = players.iter().map(String::as_str).collect::<Vec<_>>();
            play::team_members(&name, &names, join)
        }
        EntityPacket::TabList(header, footer) => play::tab_list(&message_tag(&header), &message_tag(&footer)).ok()?,
        EntityPacket::Objective(name, action, display) => match action {
            0 => play::add_objective(&name, &display),
            1 => play::remove_objective(&name),
            2 => play::change_objective(&name, &display),
            _ => return None,
        },
        EntityPacket::DisplayObjective(slot, name) => play::set_display_objective(slot, &name),
        EntityPacket::Score(owner, name, value, display, format) => {
            play::set_score(&owner, &name, value, display.as_ref().map(message_tag).as_ref(), format.as_ref())
        }
        EntityPacket::ResetScore(owner, name) => play::reset_score(&owner, name.as_deref()),
        EntityPacket::Passengers(id, passengers) => play::set_passengers(id, &passengers),
        EntityPacket::PlayerInfo(actions, profiles) => {
            let names = profiles.iter().map(|p| p.display_name.as_ref().map(message_tag)).collect::<Vec<_>>();
            let entries = profiles.iter().zip(&names).map(|(p,name)| play::PlayerEntry {
                id:p.uuid, name:&p.name, properties:&p.properties, chat_session:None, game_type:p.mode,
                latency:p.latency, display_name:name.as_ref(), list_order:p.order, skin_parts:if p.hat { 0xff } else { 0 },
            }).collect::<Vec<_>>();
            play::player_info_update(actions, entries.iter().zip(profiles.iter().map(|p|p.listed))).ok()?
        }
        EntityPacket::PlayerRemove(ids) => play::player_info_remove(&ids),
    })
}

impl Game {
    pub(super) fn send_entity_packets(&self, viewer:u128, packets:Vec<EntityPacket>, bundle:bool) -> bool {
        let Some(id)=self.player_by_uuid(viewer) else { return false };
        let mut bytes=0;
        let mut output=Vec::with_capacity(packets.len());
        for packet in packets {
            let Some(packet)=encode(packet) else { return false };
            bytes+=packet.len();
            if packet.len()>2<<20 || bytes>8<<20 {return false;}
            output.push(packet);
        }
        let commands=&self.peers[&id].commands;
        if bundle { send(commands,play::bundle_delimiter()); }
        for packet in output {send(commands,packet);}
        if bundle { send(commands,play::bundle_delimiter()); }
        true
    }
}
