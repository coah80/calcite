use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use calcite_protocol::Reader;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

pub fn connect(data: &[u8], player: u128) -> Result<UdpSocket, String> {
    let mut reader = Reader::new(data);
    let key = reader.bytes(16).map_err(|_| "truncated voice key")?;
    let port = u16::try_from(reader.i32().map_err(|_| "missing UDP port")?)
        .map_err(|_| "invalid UDP port")?;
    if port == 0 || reader.uuid().map_err(|_| "missing UUID")? != player {
        return Err("invalid voice connection details".into());
    }
    let cipher = Aes128Gcm::new_from_slice(key).map_err(|_| "invalid voice key")?;
    let socket = voice_socket(port)?;
    let mut auth = vec![5];
    auth.extend(player.to_be_bytes());
    auth.extend(key);
    exchange(&socket, &cipher, player, &auth, 6)?;
    exchange(&socket, &cipher, player, &[9], 10)?;
    Ok(socket)
}

fn exchange(
    socket: &UdpSocket,
    cipher: &Aes128Gcm,
    player: u128,
    request: &[u8],
    expected: u8,
) -> Result<(), String> {
    let mut nonce = [0; 12];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let encrypted = cipher
        .encrypt(&Nonce::from(nonce), request)
        .map_err(|_| "voice encryption failed")?;
    let mut packet = vec![255];
    packet.extend(player.to_be_bytes());
    calcite_protocol::write_varint(&mut packet, (nonce.len() + encrypted.len()) as i32);
    packet.extend(nonce);
    packet.extend(encrypted);
    socket.send(&packet).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let mut bytes = [0; 2048];
        let size = socket
            .recv(&mut bytes)
            .map_err(|e| format!("voice packet {expected}: {e}"))?;
        let mut reader = Reader::new(&bytes[..size]);
        if reader.u8().ok() != Some(255) {
            return Err("invalid voice packet prefix".into());
        }
        let body = reader
            .byte_array(2048)
            .map_err(|_| "invalid voice packet length")?;
        reader.finish().map_err(|_| "trailing voice bytes")?;
        let (iv, ciphertext) = body.split_at_checked(12).ok_or("missing voice nonce")?;
        let decoded = cipher
            .decrypt(Nonce::from_slice(iv), ciphertext)
            .map_err(|_| "invalid voice authentication tag")?;
        if decoded == [expected] {
            return Ok(());
        }
        if decoded != [8] {
            return Err(format!(
                "unexpected voice packet type {:?}",
                decoded.first()
            ));
        }
    }
    Err(format!("voice packet {expected} timed out"))
}

fn voice_socket(port: u16) -> Result<UdpSocket, String> {
    let socket = UdpSocket::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    socket
        .connect(("127.0.0.1", port))
        .map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;
    Ok(socket)
}

pub fn player_info() -> Result<Vec<u8>, String> {
    use rsa::{Generate, PrivateKey, pkcs8::EncodePublicKey};
    let key = PrivateKey::generate()
        .to_public_key()
        .to_public_key_der()
        .map_err(|e| e.to_string())?;
    let mut info = vec![10, 0, 0];
    for version in [calcite_data::VERSION_NAME, "2.2.1"] {
        info.extend((version.len() as u16).to_be_bytes());
        info.extend(version.as_bytes());
    }
    info.extend((key.as_bytes().len() as i32).to_be_bytes());
    info.extend(key.as_bytes());
    Ok(info)
}

pub fn plasmo(data: &[u8]) -> Result<UdpSocket, String> {
    let mut reader = Reader::new(data);
    let secret = reader.bytes(16).map_err(|_| "missing UDP session")?;
    let size = reader.u16().map_err(|_| "missing UDP host")?;
    reader
        .bytes(size as usize)
        .map_err(|_| "truncated UDP host")?;
    let port = u16::try_from(reader.i32().map_err(|_| "missing UDP port")?)
        .map_err(|_| "invalid UDP port")?;
    reader.finish().map_err(|_| "trailing connection bytes")?;
    let socket = voice_socket(port)?;
    let mut packet = 1318061289i32.to_be_bytes().to_vec();
    packet.push(1);
    packet.extend(secret);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as i64;
    packet.extend(now.to_be_bytes());
    packet.extend(now.to_be_bytes());
    socket.send(&packet).map_err(|e| e.to_string())?;
    let mut reply = [0; 2048];
    let len = socket
        .recv(&mut reply)
        .map_err(|e| format!("Plasmo Voice keepalive: {e}"))?;
    if len < 37 || reply[..21] != packet[..21] {
        return Err("invalid Plasmo Voice UDP keepalive".into());
    }
    packet[29..37].copy_from_slice(&reply[29..37]);
    socket.send(&packet).map_err(|e| e.to_string())?;
    Ok(socket)
}
