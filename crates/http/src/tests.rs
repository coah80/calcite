use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::Generate;
use p256::pkcs8::EncodePrivateKey;
use rcgen::{CertificateParams, PKCS_ECDSA_P256_SHA256, PublicKeyData, SignatureAlgorithm};
use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use ureq::tls::{Certificate, RootCerts, TlsConfig};

use super::{direct, provider};

struct LocalKey {
    key: SigningKey,
    point: p256::Sec1Point,
}

impl PublicKeyData for LocalKey {
    fn der_bytes(&self) -> &[u8] {
        self.point.as_bytes()
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ECDSA_P256_SHA256
    }
}

impl rcgen::SigningKey for LocalKey {
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        let signature: Signature = self.key.sign(msg);
        Ok(signature.to_der().as_bytes().to_vec())
    }
}

#[test]
fn rejects_unknown_issuer_and_accepts_explicit_trust() {
    let key = SigningKey::try_generate().unwrap();
    let private = key.to_pkcs8_der().unwrap();
    let point = key.verifying_key().to_sec1_point(false);
    let mut params = CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
    params.serial_number = Some(1u64.into());
    let cert = params.self_signed(&LocalKey { key, point }).unwrap();
    let config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions().unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivatePkcs8KeyDer::from(private.as_bytes().to_vec()).into())
        .unwrap();
    let config = Arc::new(config);
    let timeout = Duration::from_secs(5);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("https://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for trusted in [false, true] {
            let (socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(timeout)).unwrap();
            let session = ServerConnection::new(config.clone()).unwrap();
            let mut stream = BufReader::new(StreamOwned::new(session, socket));
            let mut line = String::new();
            if !trusted {
                assert!(stream.read_line(&mut line).is_err());
                continue;
            }
            while stream.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                line.clear();
            }
            stream.get_mut().write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap();
            stream.get_mut().flush().unwrap();
        }
    });
    let error = direct(timeout).get(&url).call().unwrap_err();
    let tls_error = match &error {
        ureq::Error::Rustls(error) => Some(error),
        ureq::Error::Io(error) => error.get_ref().and_then(|cause| cause.downcast_ref::<rustls::Error>()),
        _ => None,
    };
    assert!(matches!(tls_error, Some(rustls::Error::InvalidCertificate(_))), "{error:?}");
    let roots = RootCerts::new_with_certs(&[Certificate::from_der(cert.der()).to_owned()]);
    let tls = TlsConfig::builder()
        .root_certs(roots)
        .unversioned_rustls_crypto_provider(provider())
        .build();
    let agent = ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(timeout)).proxy(None).build().new_agent();
    assert_eq!(agent.get(&url).call().unwrap().status(), 204);
    server.join().unwrap();
}
