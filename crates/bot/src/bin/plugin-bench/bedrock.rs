pub(super) mod crypto;
mod inventory;

use super::{raknet, nethernet};
use calcite_protocol::{DecodeError, Reader, write_varint, write_varlong};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use std::io::{Error, Read, Result, Write};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    V2193 = 2193,
    V2259 = 2259,
}

impl Protocol {
    pub fn selection(input: &str) -> Result<(Self, &str)> {
        match input.split_once(' ') {
            Some(("2259", rest)) => Ok((Self::V2259, rest)),
            Some(("2193", rest)) => Ok((Self::V2193, rest)),
            Some((prefix, _)) if prefix.parse::<u32>().is_ok() => {
                Err(Error::other("unsupported Bedrock protocol"))
            }
            _ => Ok((Self::V2193, input)),
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::V2193 => "1.26.50",
            Self::V2259 => "1.26.70",
        }
    }

    fn network_settings(self, input: &mut Reader<'_>) -> Result<usize> {
        let fields = input.bytes(4).map_err(malformed)?;
        if fields[2..] != [0, 0] {
            return Err(Error::other("server did not negotiate DEFLATE"));
        }
        input.bool().map_err(malformed)?;
        input.u8().map_err(malformed)?;
        input.bytes(4).map_err(malformed)?;
        if self == Self::V2259 {
            input.u8().map_err(malformed)?;
        }
        complete(input)?;
        Ok(u16::from_le_bytes([fields[0], fields[1]]) as usize)
    }
}

fn complete(input: &Reader<'_>) -> Result<()> {
    if input.remaining() != 0 {
        return Err(Error::other(format!(
            "{} unexpected Bedrock packet bytes",
            input.remaining()
        )));
    }
    Ok(())
}

const XUID: &str = "281474976710657";
const MAX_BATCH: usize = 16 << 20;

fn malformed(error: DecodeError) -> Error {
    Error::other(format!("invalid Bedrock field {error:?}"))
}

fn string(out: &mut Vec<u8>, value: &str) {
    write_varint(out, value.len() as i32);
    out.extend(value.as_bytes());
}

fn text(input: &mut Reader<'_>) -> Result<String> {
    input.utf(32767).map_err(malformed)
}

fn resource_packs(input: &mut Reader<'_>) -> Result<Vec<String>> {
    let mut packs = Vec::new();
    input.bytes(4 + 16).map_err(malformed)?;
    text(input)?;
    for _ in 0..input.length(1024).map_err(malformed)? {
        let high = input.i64().map_err(malformed)?.swap_bytes() as u64;
        let low = input.i64().map_err(malformed)?.swap_bytes() as u64;
        let uuid = calcite_java_core::uuid::uuid_to_string((u128::from(high) << 64) | u128::from(low));
        let version = text(input)?;
        let size = input.i64().map_err(malformed)?.swap_bytes();
        if size <= 0 { return Err(Error::other("invalid resource pack size")); }
        packs.push(format!("ResourcePacksInfo {uuid} {version} {size} bytes"));
        for _ in 0..3 {
            text(input)?;
        }
        input.bytes(3).map_err(malformed)?;
        text(input)?;
    }
    complete(input)?;
    Ok(packs)
}

fn pack_stack(input: &mut Reader<'_>, protocol: Protocol) -> Result<()> {
    input.bool().map_err(malformed)?;
    for _ in 0..input.length(1024).map_err(malformed)? {
        for _ in 0..3 {
            text(input)?;
        }
    }
    text(input)?;
    let count = input.i32().map_err(malformed)?.swap_bytes();
    if !(0..=1024).contains(&count) {
        return Err(Error::other("invalid experiment count"));
    }
    for _ in 0..count {
        text(input)?;
        input.bool().map_err(malformed)?;
    }
    input.bool().map_err(malformed)?;
    match protocol {
        Protocol::V2193 => {
            input.bool().map_err(malformed)?;
        }
        Protocol::V2259 => {
            input.u8().map_err(malformed)?;
        }
    }
    complete(input)
}

fn chat(input: &mut Reader<'_>) -> Result<String> {
    for _ in 0..3 {
        text(input)?;
    }
    let original = text(input)?;
    let redacted = text(input)?;
    text(input)?;
    text(input)?;
    if input.bool().map_err(malformed)? {
        text(input)?;
    }
    if input.bool().map_err(malformed)? {
        for _ in 0..4 {
            if input.bool().map_err(malformed)? {
                text(input)?;
            }
        }
    }
    complete(input)?;
    Ok(if redacted.is_empty() {
        original
    } else {
        redacted
    })
}

fn message(input: &mut Reader<'_>, protocol: Protocol) -> Result<String> {
    input.bool().map_err(malformed)?;
    let layout = input.u8().map_err(malformed)?;
    input.u8().map_err(malformed)?;
    if layout == 1 {
        text(input)?;
    }
    let mut message = text(input)?;
    if layout == 2 {
        for _ in 0..input.length(1024).map_err(malformed)? {
            message.push(' ');
            message.push_str(&text(input)?);
        }
        if protocol == Protocol::V2259 {
            input.bool().map_err(malformed)?;
        }
    } else if layout > 2 {
        return Err(Error::other("invalid text layout"));
    }
    text(input)?;
    text(input)?;
    if input.bool().map_err(malformed)? {
        text(input)?;
    }
    complete(input)?;
    Ok(message)
}

#[derive(Default)]
struct Batch {
    threshold: Option<usize>,
    inbound: Option<crypto::Stream>,
    outbound: Option<crypto::Stream>,
}

impl Batch {
    fn encode(&mut self, id: i32, body: &[u8]) -> Result<Vec<u8>> {
        let mut packet = Vec::new();
        write_varint(&mut packet, id);
        packet.extend(body);
        let mut batch = Vec::new();
        write_varint(&mut batch, packet.len() as i32);
        batch.extend(packet);
        if let Some(threshold) = self.threshold {
            if batch.len() >= threshold {
                let mut stream = DeflateEncoder::new(vec![0], Compression::fast());
                stream.write_all(&batch)?;
                batch = stream.finish()?;
            } else {
                batch.insert(0, 255);
            }
        }
        if let Some(cipher) = &mut self.outbound {
            cipher.encrypt(&mut batch);
        }
        Ok(batch)
    }

    fn decode(&mut self, body: &mut [u8]) -> Result<Vec<u8>> {
        let body = if let Some(cipher) = &mut self.inbound {
            cipher.decrypt(body)?
        } else {
            body
        };
        if self.threshold.is_none() {
            return Ok(body.to_vec());
        }
        match body.split_first() {
            Some((255, plain)) => Ok(plain.to_vec()),
            Some((0, compressed)) => {
                let mut plain = Vec::new();
                DeflateDecoder::new(compressed)
                    .take((MAX_BATCH + 1) as u64)
                    .read_to_end(&mut plain)?;
                if plain.len() > MAX_BATCH {
                    return Err(Error::other("oversized Bedrock batch"));
                }
                Ok(plain)
            }
            _ => Err(Error::other("unknown Bedrock compression selector")),
        }
    }
}

enum Connection {
    RakNet(raknet::connected::Connection),
    NetherNet(Box<nethernet::Connection>),
}

impl Connection {
    fn receive(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        match self {
            Self::NetherNet(link) => link.receive(deadline),
            Self::RakNet(link) => {
                let Some(mut packet) = link.receive(deadline)? else { return Ok(None) };
                if packet.first() != Some(&254) {
                    return Err(Error::other("missing Bedrock batch marker"));
                }
                packet.remove(0);
                Ok(Some(packet))
            }
        }
    }
}

pub struct Client {
    protocol: Protocol,
    connection: Connection,
    batch: Batch,
    pub name: String,
    pub messages: Vec<String>,
    entity: Option<i64>,
    chunks: usize,
    initialized: bool,
}

impl Client {
    fn packet(&mut self, id: i32, body: &[u8]) -> Result<()> {
        let mut batch = self.batch.encode(id, body)?;
        match &mut self.connection {
            Connection::NetherNet(link) => link.send(&batch),
            Connection::RakNet(link) => {
                batch.insert(0, 254);
                link.send(&batch)
            }
        }
    }

    pub fn connect(
        port: u16,
        protocol: Protocol,
        name: &str,
        rejection: Option<&str>,
        webrtc: Option<u16>,
    ) -> Result<Self> {
        let key = crypto::generate()?;
        let connection = if let Some(udp) = webrtc {
            Connection::NetherNet(Box::new(nethernet::Connection::connect(port,name,&key,udp)?))
        } else {
            Connection::RakNet(raknet::connected::Connection::connect(port)?)
        };
        let mut client = Self {
            protocol,
            connection,
            batch: Batch::default(),
            name: name.to_string(),
            messages: Vec::new(),
            entity: None,
            chunks: 0,
            initialized: false,
        };
        client.packet(193, &(protocol as i32).to_be_bytes())?;
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut stage = "NetworkSettings";
        loop {
            let mut wire = client
                .connection
                .receive(deadline)?
                .ok_or_else(|| Error::other(format!("waiting for {stage}")))?;
            let data = client.batch.decode(&mut wire)?;
            let mut batch = Reader::new(&data);
            while batch.remaining() > 0 {
                let mut input = Reader::new(batch.byte_array(MAX_BATCH).map_err(malformed)?);
                let id = input.varint().map_err(malformed)? & 1023;
                if std::env::var_os("CALCITE_BENCH_VERBOSE").is_some() {
                    println!(
                        "Bedrock received {id} ({} bytes) while waiting for {stage}",
                        input.remaining()
                    );
                }
                match id {
                    143 if stage == "NetworkSettings" => {
                        client.batch.threshold = Some(protocol.network_settings(&mut input)?);
                        client.packet(
                            1,
                            &crypto::login(
                                &key,
                                protocol,
                                name,
                                port,
                                rejection == Some("tamper"),
                            )?,
                        )?;
                        if rejection.is_some() {
                            if batch.remaining() != 0 {
                                return Err(Error::other("extra packet after NetworkSettings"));
                            }
                            return Ok(client);
                        }
                        stage = "ServerToClientHandshake";
                    }
                    3 if stage == "ServerToClientHandshake" => {
                        let secret = crypto::handshake(&key, &text(&mut input)?)?;
                        if webrtc.is_none() {
                            client.batch.inbound = Some(crypto::Stream::new(secret));
                            client.batch.outbound = Some(crypto::Stream::new(secret));
                        }
                        client.packet(4, &[])?;
                        stage = "ResourcePacksInfo";
                    }
                    6 if stage == "ResourcePacksInfo" || webrtc.is_some() && stage == "ServerToClientHandshake" => {
                        for pack in resource_packs(&mut input)? {
                            println!("{name} {pack}");
                            client.messages.push(pack);
                        }
                        client.packs(2, "downloadingfinished")?;
                        stage = "ResourcePackStack";
                    }
                    7 if stage == "ResourcePackStack" => {
                        pack_stack(&mut input, protocol)?;
                        client.packs(3, "resourcepackstackfinished")?;
                        stage = "StartGame";
                    }
                    11 if stage == "StartGame" => {
                        input.varlong().map_err(malformed)?;
                        let entity = input.varlong().map_err(malformed)?;
                        client.entity = Some(entity);
                        client.packet(69, &[8, 4])?;
                        stage = "PLAYER_SPAWN and LevelChunk";
                    }
                    _ => client.play_packet(id, &mut input)?,
                }
            }
            if client.initialized && client.chunks > 0 {
                println!(
                    "{name} reached Play on {}, {} chunks, PLAYER_SPAWN and SetLocalPlayerAsInitialized",
                    protocol as i32, client.chunks
                );
                return Ok(client);
            }
        }
    }

    pub fn poll_rejection(&mut self, expected: &str) -> Result<bool> {
        let wire = self
            .connection
            .receive(Instant::now() + Duration::from_millis(25));
        let mut wire = match wire {
            Ok(Some(wire)) => wire,
            Ok(None) => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionAborted => return Ok(true),
            Err(e) => return Err(e),
        };
        let data = self.batch.decode(&mut wire)?;
        let mut batch = Reader::new(&data);
        let mut packet = Reader::new(batch.byte_array(MAX_BATCH).map_err(malformed)?);
        let id = packet.varint().map_err(malformed)? & 1023;
        if id != 5 || batch.remaining() != 0 {
            return Err(Error::other(format!(
                "expected rejection, received packet {id}"
            )));
        }
        let reason = disconnect(&mut packet)?;
        if !reason.contains(expected) {
            return Err(Error::other(format!("unexpected rejection {reason}")));
        }
        Ok(true)
    }

    fn packs(&mut self, status: u8, label: &str) -> Result<()> {
        let mut body = vec![status];
        string(&mut body, label);
        self.packet(8, &body)
    }

    fn play_packet(&mut self, id: i32, input: &mut Reader<'_>) -> Result<()> {
        match id {
            2 => match input.i32().map_err(malformed)? {
                0 => {}
                3 => {
                    let entity = self
                        .entity
                        .ok_or_else(|| Error::other("spawn before StartGame"))?;
                    let mut body = Vec::new();
                    write_varlong(&mut body, entity);
                    self.packet(113, &body)?;
                    self.initialized = true;
                }
                status => return Err(Error::other(format!("PlayStatus {status}"))),
            },
            5 => {
                return Err(Error::other(format!(
                    "Bedrock disconnected ({})",
                    disconnect(input)?
                )));
            }
            9 => {
                let line = message(input, self.protocol)?;
                println!("{} Text {line}", self.name);
                self.messages.push(line);
            }
            361 if self.protocol == Protocol::V2259 => {
                let line = chat(input)?;
                println!("{} Chat {line}", self.name);
                self.messages.push(line);
            }
            21 if self.protocol == Protocol::V2259 => {
                let mut position = [0; 3];
                for coordinate in &mut position {
                    let raw = input.varint().map_err(malformed)? as u32;
                    *coordinate = (raw >> 1) as i32 ^ -((raw & 1) as i32);
                }
                let [x, y, z] = position;
                let runtime = input.varint().map_err(malformed)?;
                let _flags = input.varint().map_err(malformed)?;
                let layer = input.varint().map_err(malformed)?;
                complete(input)?;
                let update = format!("UpdateBlock {x} {y} {z} layer {layer} runtime {runtime}");
                println!("{} {update}", self.name);
                self.messages.push(update);
            }
            49 | 50 if self.protocol == Protocol::V2259 => {
                for update in inventory::updates(id,input)? {
                    if !update.ends_with(" x0") { println!("{} {update}", self.name); }
                    self.messages.push(update);
                }
            }
            58 if self.entity.is_some() => {
                for _ in 0..4 {
                    input.varint().map_err(malformed)?;
                }
                if input.bool().map_err(malformed)? {
                    input.varint().map_err(malformed)?;
                }
                input.bool().map_err(malformed)?;
                let blobs = input.length(MAX_BATCH / 8).map_err(malformed)?;
                input.bytes(blobs * 8).map_err(malformed)?;
                let payload = input.byte_array(MAX_BATCH).map_err(malformed)?;
                if self.protocol == Protocol::V2259 {
                    input.bool().map_err(malformed)?;
                }
                if input.remaining() != 0 || payload.is_empty() && blobs == 0 {
                    return Err(Error::other("invalid LevelChunk payload"));
                }
                self.chunks += 1;
            }
            115 if input.remaining() == 9 => {
                let mut response = input.rest().to_vec();
                if response[8] != 0 {
                    response[8] = 0;
                    self.packet(115, &response)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn poll(&mut self, wait: Duration) -> Result<()> {
        let Some(mut wire) = self.connection.receive(Instant::now() + wait)? else {
            return Ok(());
        };
        let data = self.batch.decode(&mut wire)?;
        let mut batch = Reader::new(&data);
        while batch.remaining() > 0 {
            let mut input = Reader::new(batch.byte_array(MAX_BATCH).map_err(malformed)?);
            let id = input.varint().map_err(malformed)? & 1023;
            self.play_packet(id, &mut input)?;
        }
        Ok(())
    }

    pub fn send(&mut self, line: &str) -> Result<()> {
        if let Some(emote) = line.strip_prefix("emote ") {
            if self.protocol != Protocol::V2259 || !self.initialized {
                return Err(Error::other("expected Bedrock 2259 Play state"));
            }
            let mut body = Vec::new();
            write_varlong(&mut body,self.entity.ok_or_else(||Error::other("missing runtime ID"))?);
            string(&mut body,emote);
            write_varint(&mut body,40);
            string(&mut body,XUID);
            string(&mut body,"");
            body.push(0);
            self.packet(0x8a,&body)
        } else if line.starts_with('/') {
            let mut body = Vec::new();
            string(&mut body, line);
            string(&mut body, "player");
            body.extend(((crypto::UUID >> 64) as u64).to_le_bytes());
            body.extend((crypto::UUID as u64).to_le_bytes());
            string(&mut body, "");
            body.extend(0i64.to_le_bytes());
            body.push(0);
            string(&mut body, "latest");
            self.packet(77, &body)
        } else {
            let mut body = vec![0, 1, 1];
            for value in [&self.name, line, XUID, ""] {
                string(&mut body, value);
            }
            body.push(0);
            self.packet(9, &body)
        }
    }

    pub fn quit(mut self) -> Result<()> {
        match &mut self.connection {
            Connection::RakNet(link) => link.send(&[21]),
            Connection::NetherNet(link) => link.close(),
        }
    }
}

fn disconnect(input: &mut Reader<'_>) -> Result<String> {
    let code = input.varint().map_err(malformed)?;
    if input.varint().map_err(malformed)? != 0 {
        return Ok(format!("reason {code}"));
    }
    text(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_settings_and_translation_layouts() {
        for protocol in [Protocol::V2193, Protocol::V2259] {
            let mut settings = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
            let mut translated = vec![1, 2, 2];
            string(&mut translated, "key");
            translated.push(1);
            string(&mut translated, "arg");
            if protocol == Protocol::V2259 {
                settings.push(0);
                translated.push(1);
            }
            translated.extend([0, 0, 0]);
            assert_eq!(
                protocol
                    .network_settings(&mut Reader::new(&settings))
                    .unwrap(),
                256
            );
            assert_eq!(
                message(&mut Reader::new(&translated), protocol).unwrap(),
                "key arg"
            );
            settings.pop();
            translated.pop();
            assert!(
                protocol
                    .network_settings(&mut Reader::new(&settings))
                    .is_err()
            );
            assert!(message(&mut Reader::new(&translated), protocol).is_err());
        }
    }

    #[test]
    fn signed_chat_reads_optional_room_and_formatting() {
        let mut packet = Vec::new();
        for field in [
            "key",
            "sender",
            "id",
            "original",
            "display",
            "author",
            "signature",
        ] {
            string(&mut packet, field);
        }
        packet.push(1);
        string(&mut packet, "room");
        packet.extend([1, 1]);
        string(&mut packet, "prefix");
        packet.extend([0, 0, 0]);
        assert_eq!(chat(&mut Reader::new(&packet)).unwrap(), "display");
        for end in 0..packet.len() {
            assert!(chat(&mut Reader::new(&packet[..end])).is_err());
        }
    }

    #[test]
    fn encrypted_batches_span_compression_and_cipher_boundaries() {
        let mut batch = Batch {
            threshold: Some(24),
            inbound: Some(crypto::Stream::new([37; 32])),
            outbound: Some(crypto::Stream::new([37; 32])),
        };
        for size in [0, 1, 16, 30, 6000, 9] {
            let body = vec![42; size];
            let mut packet = batch.encode(9, &body).unwrap();
            let decoded = batch.decode(&mut packet).unwrap();
            let mut reader = Reader::new(&decoded);
            assert_eq!(reader.length(MAX_BATCH).unwrap(), size + 1);
            assert_eq!(reader.varint().unwrap(), 9);
            assert_eq!(reader.rest(), body);
        }
        let mut bad = batch.encode(9, b"tampered").unwrap();
        bad[3] ^= 1;
        assert!(batch.decode(&mut bad).is_err());
    }

    #[test]
    fn login_signatures_and_ecdh_handshake_are_verified() {
        use calcite_java_core::base64::encode;
        use p384::ecdsa::{Signature, SigningKey, signature::Signer};
        use p384::pkcs8::EncodePublicKey;
        use sha2::{Digest, Sha256};
        let server = crypto::generate().unwrap();
        let client = crypto::generate().unwrap();
        let public = encode(server.public_key().to_public_key_der().unwrap().as_bytes());
        let header = serde_json::json!({"alg":"ES384","x5u":public});
        use super::crypto::url;
        let data = format!(
            "{}.{}",
            url(header.to_string().as_bytes()),
            url(br#"{"salt":"YWJj"}"#)
        );
        let signature: Signature = SigningKey::from(&server).sign(data.as_bytes());
        let mut bytes = signature.to_bytes();
        let token = format!("{data}.{}", url(&bytes));
        let secret =
            p384::ecdh::diffie_hellman(server.to_nonzero_scalar(), client.public_key().as_affine());
        let key: [u8; 32] = Sha256::new()
            .chain_update(b"abc")
            .chain_update(secret.raw_secret_bytes())
            .finalize()
            .into();
        assert_eq!(crypto::handshake(&client, &token).unwrap(), key);
        bytes[0] ^= 1;
        assert!(crypto::handshake(&client, &format!("{data}.{}", url(&bytes))).is_err());
    }
}
