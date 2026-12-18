pub mod connected;
use std::io;
use std::net::{Ipv4Addr,UdpSocket};
use std::time::{Duration,SystemTime,UNIX_EPOCH};

const MAGIC:[u8;16]=[0,255,255,0,254,254,254,254,253,253,253,253,18,52,86,120];
const MOTD:&str="Calcite UDP check";

pub fn configuration()->io::Result<(u16,String)>{
    let listener=UdpSocket::bind((Ipv4Addr::LOCALHOST,0))?;
    let port=listener.local_addr()?.port();
    let transport=UdpSocket::bind((Ipv4Addr::LOCALHOST,0))?;
    let webrtc=transport.local_addr()?.port();
    let signaling=UdpSocket::bind((Ipv4Addr::LOCALHOST,0))?.local_addr()?.port();
    Ok((port,config("both",port,webrtc,signaling)))
}

pub fn config(mode:&str,port:u16,webrtc:u16,signaling:u16)->String{
    format!("config-version: 12
bedrock:
  address: 127.0.0.1
  port: {port}
  webrtc-port: {webrtc}
  transport: {mode}
  signaling:
    mode: builtin
    port: {signaling}
    stun-discovery: false
motd:
  primary-motd: {MOTD}
  passthrough-motd: false
  passthrough-player-counts: true
  integrated-ping-passthrough: true
")
}

fn verify_header(packet:&[u8],time:[u8;8])->Result<(),String>{
    if packet.len()<33||packet[0]!=0x1c||packet[1..9]!=time||packet[17..33]!=MAGIC{
        return Err("invalid RakNet unconnected pong header".into());
    }
    Ok(())
}

fn verify(packet:&[u8],time:[u8;8],protocol:u32,players:usize)->Result<String,String>{
    verify_header(packet,time)?;
    if packet.len()<35{return Err("missing RakNet advertisement".into());}
    let length=u16::from_be_bytes([packet[33],packet[34]]) as usize;
    if packet.len()!=35+length{return Err("invalid RakNet advertisement length".into());}
    let text=std::str::from_utf8(&packet[35..]).map_err(|e|e.to_string())?;
    let fields=text.split(';').collect::<Vec<_>>();
    if fields.len()<6||fields[0]!="MCPE"||!fields[1].contains(MOTD)||fields[2].parse()!=Ok(protocol)
        ||fields[3].is_empty()||fields[4].parse()!=Ok(players)||fields[5].parse::<usize>().unwrap_or_default()<players.max(1){
        return Err(format!("unexpected Bedrock advertisement {text:?}, expected {MOTD}, protocol {protocol}, {players} online"));
    }
    Ok(text.to_owned())
}

fn exchange(port:u16)->Result<(Vec<u8>,[u8;8]),String>{
    let socket=UdpSocket::bind((Ipv4Addr::LOCALHOST,0)).map_err(|e|e.to_string())?;
    socket.connect((Ipv4Addr::LOCALHOST,port)).map_err(|e|e.to_string())?;
    socket.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e|e.to_string())?;
    let time=(SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e|e.to_string())?.as_millis() as u64).to_be_bytes();
    let mut ping=[0;33];
    ping[0]=1;
    ping[1..9].copy_from_slice(&time);
    ping[9..25].copy_from_slice(&MAGIC);
    getrandom::fill(&mut ping[25..]).map_err(|e|e.to_string())?;
    socket.send(&ping).map_err(|e|e.to_string())?;
    let mut reply=[0;65535];
    let length=socket.recv(&mut reply).map_err(|e|format!("RakNet ping on UDP port {port} failed ({e})"))?;
    Ok((reply[..length].to_vec(),time))
}

pub fn transport_ping(port:u16)->Result<(),String>{
    let (packet,time)=exchange(port)?;
    verify_header(&packet,time)
}

pub fn ping(port:u16,protocol:u32,players:usize)->Result<String,String>{
    let (packet,time)=exchange(port)?;
    verify(&packet,time,protocol,players)
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn verifies_pong_identity_and_live_advertisement(){
        let time=12345u64.to_be_bytes();
        let advertisement=format!("MCPE;{MOTD};2259;1.0;1;20;12345;Server;Survival;");
        let mut pong=vec![0x1c];
        pong.extend(time);
        pong.extend(12345u64.to_be_bytes());
        pong.extend(MAGIC);
        pong.extend((advertisement.len() as u16).to_be_bytes());
        pong.extend(advertisement.as_bytes());
        assert_eq!(verify(&pong,time,2259,1).unwrap(),advertisement);
        assert!(verify(&pong,time,2259,0).is_err());
        assert!(verify(&pong,time,1,1).is_err());
        for i in 0..pong.len(){assert!(verify(&pong[..i],time,2259,1).is_err());}
        for index in [0,1,17,33,35,40]{
            pong[index]^=1;
            assert!(verify(&pong,time,2259,1).is_err());
            pong[index]^=1;
        }
    }
}
