use std::io::{Read, Write};
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};

use super::management::SECRET;
use super::ws::{self, connect, http_exchange, upgrade_request};

#[derive(Debug)]
struct TrustAll;

impl ServerCertVerifier for TrustAll {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        calcite_http::provider().signature_verification_algorithms.supported_schemes()
    }
}

pub fn transcript(port: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let provider = calcite_http::provider();
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("the protocol versions are valid")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(TrustAll))
        .with_no_client_auth();
    let name = ServerName::try_from("localhost").expect("a valid name");
    let connection = ClientConnection::new(Arc::new(config), name).expect("a TLS client");
    let mut stream = StreamOwned::new(connection, connect(port));
    let request = upgrade_request("/", &[("Authorization", &format!("Bearer {SECRET}"))]);
    stream.write_all(request.as_bytes()).expect("the server reads the upgrade");
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
        head.push(byte[0]);
    }
    lines.push(format!("tls upgrade: {:?}", String::from_utf8_lossy(&head)));
    stream.write_all(&ws::frame(1, true, br#"{"jsonrpc":"2.0","id":1,"method":"minecraft:serversettings/motd"}"#)).expect("the server reads frames");
    let mut reply = vec![0u8; 2];
    stream.read_exact(&mut reply).expect("a frame header arrives");
    let mut payload = vec![0u8; usize::from(reply[1] & 0x7f)];
    stream.read_exact(&mut payload).expect("the frame arrives");
    lines.push(format!("tls reply: {}", String::from_utf8_lossy(&payload)));
    let mut plain = connect(port);
    lines.push(format!("plain request to tls: {:?}", http_exchange(&mut plain, &request)));
    lines
}
