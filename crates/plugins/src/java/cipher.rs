use aes_gcm::{
    Aes128Gcm, Aes256Gcm, AesGcm, KeyInit, Nonce,
    aead::{Aead, consts::U12},
    aes::Aes192,
};

use super::{arg, random::rng_error};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const CIPHER: &str = "javax/crypto/Cipher";
const GENERATOR: &str = "javax/crypto/KeyGenerator";
const SECRET: &str = "javax/crypto/SecretKey";
const KEY: &str = "javax/crypto/spec/SecretKeySpec";
const PARAMETERS: &str = "javax/crypto/spec/GCMParameterSpec";

pub(super) fn native(class: &str) -> bool {
    matches!(class, CIPHER | GENERATOR | SECRET | KEY | PARAMETERS)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    match target {
        "java/security/Key" | "java/io/Serializable" => matches!(name, KEY | SECRET),
        SECRET | "java/security/spec/KeySpec" => name == KEY,
        "java/security/spec/AlgorithmParameterSpec" => name == PARAMETERS,
        _ => false,
    }
}

fn invalid_key() -> Fault {
    Fault::new(
        "java/security/InvalidKeyException",
        "expected an AES key of 128, 192 or 256 bits",
    )
}

fn transform(key: &[u8], iv: &[u8], input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let nonce = Nonce::from(<[u8; 12]>::try_from(iv).map_err(|_| {
        Fault::new(
            "java/security/InvalidAlgorithmParameterException",
            "expected a 96-bit IV",
        )
    })?);
    macro_rules! apply {
        ($algorithm:ty) => {{
            let cipher = <$algorithm>::new_from_slice(key).map_err(|_| invalid_key())?;
            if encrypt {
                cipher.encrypt(&nonce, input)
            } else {
                cipher.decrypt(&nonce, input)
            }
        }};
    }
    match key.len() {
        16 => apply!(Aes128Gcm),
        24 => apply!(AesGcm<Aes192, U12>),
        32 => apply!(Aes256Gcm),
        _ => return Err(invalid_key()),
    }
    .map_err(|_| {
        Fault::new(
            "javax/crypto/AEADBadTagException",
            "GCM authentication failed",
        )
    })
}

impl Execution<'_> {
    pub(super) fn cipher(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (GENERATOR | CIPHER, "getInstance") => {
                let expected = if m.class == GENERATOR {
                    "AES"
                } else {
                    "AES/GCM/NoPadding"
                };
                if !self.text(first()?)?.eq_ignore_ascii_case(expected) || args.len() != 1 {
                    return Err(Fault::new(
                        "java/security/NoSuchAlgorithmException",
                        self.text(first()?)?,
                    ));
                }
                let service = self.new_object(m.class)?;
                self.put(service, "algorithm", first()?)?;
                service
            }
            (GENERATOR | CIPHER | KEY, "getAlgorithm") => self.field(this, "algorithm"),
            (GENERATOR, "init") => {
                let (bits, rng) = match first()? {
                    Int(n) => (n, args.get(1).copied().unwrap_or(Null)),
                    rng => (128, rng),
                };
                if !matches!(bits, 128 | 192 | 256) {
                    return Err(Fault::new(
                        "java/security/InvalidParameterException",
                        "invalid AES key size",
                    ));
                }
                self.put(this, "size", Int(bits / 8))?;
                self.put(this, "random", rng)?;
                Null
            }
            (GENERATOR, "generateKey") => {
                let mut bytes = vec![0; self.field(this, "size").int().unwrap_or(16) as usize];
                let rng = self.field(this, "random");
                if rng == Null {
                    getrandom::fill(&mut bytes).map_err(rng_error)?;
                } else {
                    self.random_fill(rng, &mut bytes)?;
                }
                let key = self.allocate(KEY, Data::Bytes(bytes))?;
                self.put(key, "algorithm", self.field(this, "algorithm"))?;
                key
            }
            (KEY, "<init>") => {
                let (algorithm, range) = args.split_last().ok_or_else(invalid_key)?;
                let bytes = self.digest_slice(range)?;
                if bytes.is_empty() || *algorithm == Null {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "missing key or algorithm",
                    ));
                }
                self.object_mut(this)?.data = Data::Bytes(bytes.to_vec());
                self.put(this, "algorithm", *algorithm)?;
                Null
            }
            (KEY, "getFormat") => self.string("RAW")?,
            (KEY, "getEncoded") | (PARAMETERS, "getIV") => {
                self.allocate("[B", Data::Bytes(self.bytes(this)?.to_vec()))?
            }
            (PARAMETERS, "<init>") => {
                if first()?.int()? < 0 {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "negative tag length",
                    ));
                }
                self.object_mut(this)?.data = Data::Bytes(self.digest_slice(&args[1..])?.to_vec());
                self.put(this, "bits", first()?)?;
                Null
            }
            (PARAMETERS, "getTLen") => self.field(this, "bits"),
            (CIPHER, "init") if args.len() >= 3 => {
                let key = arg(args, 1)?;
                let spec = arg(args, 2)?;
                if !matches!(first()?.int()?, 1 | 2) {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "unsupported cipher mode",
                    ));
                }
                if self.vm.heap.class(key)? != KEY
                    || !self
                        .text(self.field(key, "algorithm"))?
                        .eq_ignore_ascii_case("AES")
                    || !matches!(self.bytes(key)?.len(), 16 | 24 | 32)
                {
                    return Err(invalid_key());
                }
                if self.vm.heap.class(spec)? != PARAMETERS
                    || self.field(spec, "bits") != Int(128)
                    || self.bytes(spec)?.len() != 12
                {
                    return Err(Fault::new(
                        "java/security/InvalidAlgorithmParameterException",
                        "expected GCM with 96-bit IV and 128-bit tag",
                    ));
                }
                self.put(this, "key", key)?;
                self.put(this, "spec", spec)?;
                self.put(this, "mode", first()?)?;
                Null
            }
            (CIPHER, "doFinal") if m.result() == "[B" => {
                let mode = self.field(this, "mode");
                if mode == Null {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "cipher requires initialization",
                    ));
                }
                let key = self.field(this, "key");
                let spec = self.field(this, "spec");
                let input = if args.is_empty() {
                    &[][..]
                } else {
                    self.digest_slice(args)?
                };
                let output = transform(self.bytes(key)?, self.bytes(spec)?, input, mode == Int(1))?;
                self.charge(output.len() / 4 + 32)?;
                if mode == Int(1) {
                    self.put(this, "mode", Null)?;
                }
                self.allocate("[B", Data::Bytes(output))?
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gcm_matches_empty_message_vector_and_rejects_tampering() {
        let key = [0; 16];
        let iv = [0; 12];
        let mut ciphertext = transform(&key, &iv, &[], true).unwrap();
        assert_eq!(
            ciphertext,
            0x58e2fccefa7e3061367f1d57a4e7455au128.to_be_bytes()
        );
        assert!(transform(&key, &iv, &ciphertext, false).unwrap().is_empty());
        ciphertext[0] ^= 1;
        assert!(transform(&key, &iv, &ciphertext, false).is_err());
    }
}
