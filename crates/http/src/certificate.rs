use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::Generate;
use p256::pkcs8::EncodePrivateKey;
use rcgen::{CertificateParams, PKCS_ECDSA_P256_SHA256, PublicKeyData, SignatureAlgorithm};
use rustls::pki_types::PrivatePkcs8KeyDer;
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

pub fn generate(host: &str) -> std::io::Result<(rcgen::Certificate, PrivatePkcs8KeyDer<'static>)> {
    let key = SigningKey::try_generate().map_err(std::io::Error::other)?;
    let private = key.to_pkcs8_der().map_err(std::io::Error::other)?;
    let point = key.verifying_key().to_sec1_point(false);
    let mut params =
        CertificateParams::new(vec![host.to_owned()]).map_err(std::io::Error::other)?;
    params.serial_number = Some(1u64.into());
    let cert = params
        .self_signed(&LocalKey { key, point })
        .map_err(std::io::Error::other)?;
    Ok((cert, PrivatePkcs8KeyDer::from(private.as_bytes().to_vec())))
}
