use super::{State,configuration_in,configuration_out,play_out};
use calcite_data::packets::play::serverbound as play_in;
use calcite_protocol::{Reader,write_varint};

pub(super) const PROTOCOL:i32=777;

fn replace_id(id:i32,body:&mut Reader)->Vec<u8>{
    let mut bytes=Vec::with_capacity(2+body.remaining());
    write_varint(&mut bytes,id);
    bytes.extend_from_slice(body.rest());
    bytes
}

pub(super) fn clientbound(state:State,bytes:&[u8])->Result<Option<Vec<u8>>,String>{
    let mut body=Reader::new(bytes);
    let id=body.varint().map_err(|e|format!("{e:?}"))?;
    let translated=match (state,id){
        (State::Configuration,2)=>configuration_out::DISCONNECT,
        (State::Configuration,3)=>configuration_out::FINISH_CONFIGURATION,
        (State::Configuration,4)=>configuration_out::KEEP_ALIVE,
        (State::Configuration,5)=>configuration_out::PING,
        (State::Configuration,15)=>configuration_out::SELECT_KNOWN_PACKS,
        (State::Play,11)=>play_out::CHUNK_BATCH_FINISHED,
        (State::Play,24)=>play_out::CUSTOM_PAYLOAD,
        (State::Play,32)=>play_out::DISCONNECT,
        (State::Play,45)=>play_out::KEEP_ALIVE,
        (State::Play,73)=>play_out::PLAYER_POSITION,
        (State::Play,124)=>play_out::SYSTEM_CHAT,
        _=>return Ok(None)
    };
    Ok(Some(replace_id(translated,&mut body)))
}

pub(super) fn serverbound(state:State,bytes:&[u8])->Result<Vec<u8>,String>{
    let mut body=Reader::new(bytes);
    let id=body.varint().map_err(|e|format!("{e:?}"))?;
    let translated=match (state,id){
        (State::Configuration,configuration_in::CLIENT_INFORMATION)=>0,
        (State::Configuration,configuration_in::FINISH_CONFIGURATION)=>3,
        (State::Configuration,configuration_in::KEEP_ALIVE)=>4,
        (State::Configuration,configuration_in::PONG)=>5,
        (State::Configuration,configuration_in::SELECT_KNOWN_PACKS)=>7,
        (State::Play,play_in::ACCEPT_TELEPORTATION)=>0,
        (State::Play,play_in::CHAT_COMMAND)=>7,
        (State::Play,play_in::CHUNK_BATCH_RECEIVED)=>11,
        (State::Play,play_in::CUSTOM_PAYLOAD)=>22,
        (State::Play,play_in::KEEP_ALIVE)=>28,
        (State::Play,play_in::PLAYER_LOADED)=>44,
        _=>return Err(format!("the 26.3 test client does not send packet {id}"))
    };
    Ok(replace_id(translated,&mut body))
}
