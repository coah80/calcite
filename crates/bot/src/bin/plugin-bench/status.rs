use std::net::SocketAddr;
use std::time::Duration;

use calcite_bot::{Client,Event};
use calcite_data::{PROTOCOL_VERSION,packets::status::clientbound};
use calcite_protocol::{Reader,handshake::{Intent,Intention},status::Serverbound};

fn packet(client:&mut Client)->Result<Vec<u8>,String>{
    match client.next(Duration::from_secs(5)).map_err(|e|e.to_string())?{
        Event::Packet(body)=>Ok(body),
        Event::Quiet=>Err("server-list request timed out".into()),
        Event::Malformed(_)=>Err("malformed server-list packet".into()),
        Event::Closed|Event::Reset=>Err("server closed during status request".into())
    }
}

pub fn ping(address:SocketAddr,input:&str)->Result<String,String>{
    let mut words=input.split_whitespace();
    let host=words.next().unwrap_or("localhost").to_owned();
    let protocol_version=words.next().map_or(Ok(PROTOCOL_VERSION),str::parse).map_err(|_|"invalid status protocol")?;
    let adjustment=words.next().map_or(Ok(0),str::parse::<i32>).map_err(|_|"invalid ping adjustment")?;
    if words.next().is_some(){return Err("expected status [host [protocol [ping-adjustment]]]".into());}
    let handshake=Intention{host,protocol_version,port:address.port(),intent:Intent::Status};
    let mut client=Client::connect(address).map_err(|e|e.to_string())?;
    let stamp=0x132769abe56dfc41;
    client.send_together(&[
        handshake.encode().map_err(|e|format!("{e:?}"))?,
        Serverbound::StatusRequest.encode(),
        Serverbound::PingRequest(stamp).encode()
    ]).map_err(|e|e.to_string())?;
    let response=packet(&mut client)?;
    let mut reader=Reader::new(&response);
    if reader.varint().ok()!=Some(clientbound::STATUS_RESPONSE){return Err("expected a status response".into());}
    let json=reader.utf(32767).map_err(|e|format!("{e:?}"))?;
    reader.finish().map_err(|e|format!("{e:?}"))?;
    let mut value=serde_json::from_str::<serde_json::Value>(&json).map_err(|e|e.to_string())?;
    if let Some(icon)=value.get_mut("favicon"){
        let data=icon.as_str().filter(|s|s.starts_with("data:image/png;base64,iVBOR")).ok_or("invalid server icon")?;
        *icon=format!("PNG ({} characters)",data.len()).into();
    }
    if packet(&mut client)?!=calcite_protocol::status::pong_response(stamp+i64::from(adjustment)){return Err("invalid latency response".into());}
    println!("[status] {value}");
    Ok(json)
}
