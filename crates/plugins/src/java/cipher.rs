mod des;

use aes_gcm::{
    Aes128Gcm, Aes256Gcm, AesGcm, KeyInit, Nonce,
    aead::{Aead, consts::U12},
    aes::Aes192,
};

use super::{arg, random::rng_error};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const MGF: &str = "java/security/spec/MGF1ParameterSpec";
pub(super) const SPECIFIED: &str = "javax/crypto/spec/PSource$PSpecified";
const SOURCE: &str = "javax/crypto/spec/PSource";
const OAEP: &str = "javax/crypto/spec/OAEPParameterSpec";
const MAC: &str = "javax/crypto/Mac";
const CIPHER: &str = "javax/crypto/Cipher";
const GENERATOR: &str = "javax/crypto/KeyGenerator";
const SECRET: &str = "javax/crypto/SecretKey";
const DES_SPEC: &str = "javax/crypto/spec/DESKeySpec";
const FACTORY: &str = "javax/crypto/SecretKeyFactory";
const DES: &str = "DES/CBC/PKCS5PADDING";
const KEY: &str = "javax/crypto/spec/SecretKeySpec";
const IV: &str = "javax/crypto/spec/IvParameterSpec";
const PARAMETERS: &str = "javax/crypto/spec/GCMParameterSpec";

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        FACTORY | DES_SPEC | MGF | SPECIFIED | SOURCE | OAEP | MAC | CIPHER | GENERATOR | SECRET | KEY | PARAMETERS | IV
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    match target {
        "java/security/Key" | "java/io/Serializable" => matches!(name, KEY | SECRET),
        SECRET => name == KEY,
        "java/security/spec/KeySpec" => matches!(name, KEY | DES_SPEC),
        "java/security/spec/AlgorithmParameterSpec" => matches!(name, MGF | OAEP | PARAMETERS | IV),
        SOURCE => name == SPECIFIED,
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

fn crypt_stream(
    key: &[u8],
    iv: &mut [u8],
    offset: u64,
    mode: &str,
    encrypt: bool,
    bytes: &mut [u8],
) -> Result<()> {
    use aes::cipher::{AsyncStreamCipher, KeyIvInit, StreamCipher, StreamCipherSeek};
    macro_rules! apply {
        ($aes:ty) => {{
            if mode.eq_ignore_ascii_case("AES/CTR/NoPadding") {
                let mut cipher =
                    ctr::Ctr128BE::<$aes>::new_from_slices(key, iv).map_err(|_| invalid_key())?;
                cipher.try_seek(offset).map_err(|_| invalid_key())?;
                cipher
                    .try_apply_keystream(bytes)
                    .map_err(|_| invalid_key())?;
            } else {
                let advance = |iv: &mut [u8], data: &[u8]| {
                    let n = data.len().min(16);
                    iv.copy_within(n.., 0);
                    iv[16 - n..].copy_from_slice(&data[data.len() - n..]);
                };
                if encrypt {
                    cfb8::Encryptor::<$aes>::new_from_slices(key, iv)
                        .map_err(|_| invalid_key())?
                        .encrypt(bytes);
                    advance(iv, bytes);
                } else {
                    let cipher = cfb8::Decryptor::<$aes>::new_from_slices(key, iv)
                        .map_err(|_| invalid_key())?;
                    advance(iv, bytes);
                    cipher.decrypt(bytes);
                }
            }
        }};
    }
    match key.len() {
        16 => apply!(aes::Aes128),
        24 => apply!(aes::Aes192),
        32 => apply!(aes::Aes256),
        _ => return Err(invalid_key()),
    }
    Ok(())
}

impl Execution<'_> {
    fn rsa_cipher(&self,cipher:Value)->bool{
        self.text(self.field(cipher,"algorithm")).is_ok_and(|name|name.eq_ignore_ascii_case("RSA")||name.eq_ignore_ascii_case("RSA/ECB/PKCS1Padding"))
    }

    fn stream_cipher(&mut self, this: Value, m: Member<'_>, args: &[Value]) -> Result<Value> {
        use Value::{Int, Null};
        let short = || {
            Fault::new(
                "javax/crypto/ShortBufferException",
                "cipher output too small",
            )
        };
        let buffers = m.descriptor.starts_with("(Ljava/nio/ByteBuffer;");
        let (mut bytes, out, start) = if buffers {
            let src = arg(args, 0)?;
            let dst = arg(args, 1)?;
            if src == dst {
                return Err(Fault::new(
                    "java/lang/IllegalArgumentException",
                    "identical buffers",
                ));
            }
            if self.field(dst, "readonly").truth() {
                return Err(Fault::new(
                    "java/nio/ReadOnlyBufferException",
                    "read-only buffer",
                ));
            }
            let bytes = self.buffer_segment(src)?.to_vec();
            if self.buffer_segment(dst)?.len() < bytes.len() {
                return Err(short());
            }
            let start =
                self.field(dst, "position").int()? + self.field(dst, "offset").int().unwrap_or(0);
            (bytes, self.field(dst, "array"), start as usize)
        } else if m.result() == "[B" {
            (
                if args.is_empty() {
                    Vec::new()
                } else {
                    self.digest_slice(args)?.to_vec()
                },
                Null,
                0,
            )
        } else {
            let n = if args.len() == 2 { 0 } else { 3 };
            let input = if n == 0 {
                Vec::new()
            } else {
                self.digest_slice(&args[..n])?.to_vec()
            };
            let start = if let Some(v) = args.get(n + 1) {
                v.int()? as usize
            } else {
                0
            };
            (input, arg(args, n)?, start)
        };
        let size = bytes.len();
        if out != Null && start.saturating_add(size) > self.bytes(out)?.len() {
            return Err(short());
        }
        self.charge(size / 4 + 32)?;
        let mut iv = self.bytes(this)?.to_vec();
        let offset = self.field(this, "position").long()?;
        crypt_stream(
            self.bytes(self.field(this, "key"))?,
            &mut iv,
            offset as u64,
            self.text(self.field(this, "algorithm"))?,
            self.field(this, "mode") == Int(1),
            &mut bytes,
        )?;
        let value = if out == Null {
            self.allocate("[B", Data::Bytes(bytes))?
        } else {
            self.write_slice(out, start, &bytes)?;
            if buffers {
                self.put(args[0], "position", self.field(args[0], "limit"))?;
                self.put(
                    args[1],
                    "position",
                    Int(self.field(args[1], "position").int()? + size as i32),
                )?;
            }
            Int(size as i32)
        };
        let next = if m.name == "doFinal" {
            iv = self.bytes(self.field(this, "spec"))?.to_vec();
            0
        } else {
            offset + size as i64
        };
        self.object_mut(this)?.data = Data::Bytes(iv);
        self.put(this, "position", Value::Long(next))?;
        Ok(value)
    }

    pub(super) fn cipher(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (MGF | SOURCE, "<init>") => {
                if first()? == Null {
                    return Err(Fault::null());
                }
                self.put(this, "algorithm", first()?)?;
                Null
            }
            (SPECIFIED, "<init>") => {
                let value = self.allocate("[B", Data::Bytes(self.bytes(first()?)?.to_vec()))?;
                self.put(this, "value", value)?;
                Null
            }
            (SPECIFIED, "getValue") => {
                let value = self.field(this, "value");
                let bytes = if value == Null {
                    Vec::new()
                } else {
                    self.bytes(value)?.to_vec()
                };
                self.allocate("[B", Data::Bytes(bytes))?
            }
            (SPECIFIED | SOURCE, "getAlgorithm") if self.vm.heap.class(this)? == SPECIFIED => {
                self.string("PSpecified")?
            }
            (SOURCE, "getAlgorithm") | (MGF, "getDigestAlgorithm") => self.field(this, "algorithm"),
            (OAEP, "<init>") => {
                for (i, key) in [
                    "getDigestAlgorithm",
                    "getMGFAlgorithm",
                    "getMGFParameters",
                    "getPSource",
                ]
                .iter()
                .enumerate()
                {
                    let value = arg(args, i)?;
                    if value == Null && i != 2 {
                        return Err(Fault::null());
                    }
                    self.put(this, key, value)?;
                }
                Null
            }
            (
                OAEP,
                "getDigestAlgorithm" | "getMGFAlgorithm" | "getMGFParameters" | "getPSource",
            ) => self.field(this, m.name),
            (MAC, "getInstance") => {
                if !matches!(
                    self.text(first()?)?.to_ascii_uppercase().as_str(),
                    "HMACSHA256" | "HMACSHA384" | "HMACSHA512"
                ) {
                    return Err(Fault::new(
                        "java/security/NoSuchAlgorithmException",
                        self.text(first()?)?,
                    ));
                }
                let mac = self.allocate(MAC, Data::Bytes(Vec::new()))?;
                self.put(mac, "algorithm", first()?)?;
                mac
            }
            (MAC, "init") => {
                let key = first()?;
                if !self.is_instance(key, KEY)? {
                    return Err(Fault::new(
                        "java/security/InvalidKeyException",
                        "expected secret key",
                    ));
                }
                self.put(this, "key", key)?;
                self.object_mut(this)?.data = Data::Bytes(Vec::new());
                Null
            }
            (MAC, "reset") => {
                self.object_mut(this)?.data = Data::Bytes(Vec::new());
                Null
            }
            (MAC, "getMacLength") => Int(
                match self
                    .text(self.field(this, "algorithm"))?
                    .to_ascii_uppercase()
                    .as_str()
                {
                    "HMACSHA256" => 32,
                    "HMACSHA384" => 48,
                    _ => 64,
                },
            ),
            (MAC, "update" | "doFinal") => {
                let key = self.field(this, "key");
                if key == Null {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "MAC is uninitialized",
                    ));
                }
                if !args.is_empty() && (m.name == "update" || args.len() == 1) {
                    let data = self.digest_input(args)?;
                    self.update_digest(this, &data)?;
                }
                if m.name == "update" {
                    Null
                } else {
                    use hmac::{Hmac, KeyInit, Mac};
                    macro_rules! authenticate {
                        ($digest:ty) => {{
                            let mut mac = Hmac::<$digest>::new_from_slice(self.bytes(key)?)
                                .map_err(|_| invalid_key())?;
                            mac.update(self.bytes(this)?);
                            mac.finalize().into_bytes().to_vec()
                        }};
                    }
                    self.charge(self.bytes(this)?.len() / 16 + 16)?;
                    let tag = match self
                        .text(self.field(this, "algorithm"))?
                        .to_ascii_uppercase()
                        .as_str()
                    {
                        "HMACSHA256" => authenticate!(sha2::Sha256),
                        "HMACSHA384" => authenticate!(sha2::Sha384),
                        _ => authenticate!(sha2::Sha512),
                    };
                    self.object_mut(this)?.data = Data::Bytes(Vec::new());
                    if let [array, offset] = args {
                        self.write_slice(*array, offset.int()? as usize, &tag)?;
                        Null
                    } else {
                        self.allocate("[B", Data::Bytes(tag))?
                    }
                }
            }
            (CIPHER, "getMaxAllowedKeyLength") => {
                let transformation = self.text(first()?)?;
                if transformation.is_empty() || !matches!(transformation.split('/').count(), 1 | 3)
                {
                    return Err(Fault::new(
                        "java/security/NoSuchAlgorithmException",
                        "invalid transformation",
                    ));
                }
                Int(i32::MAX)
            }
            (GENERATOR | CIPHER | FACTORY, "getInstance") => {
                let algorithm = self.text(first()?)?.to_ascii_uppercase();
                let supported = if m.class == FACTORY {
                    algorithm == "DES"
                } else if m.class == GENERATOR {
                    algorithm == "AES"
                } else {
                    matches!(
                        algorithm.as_str(),
                        DES | "AES/GCM/NOPADDING" | "AES/CTR/NOPADDING" | "AES/CFB8/NOPADDING" | "RSA" | "RSA/ECB/PKCS1PADDING"
                    )
                };
                if !supported || args.len() != 1 {
                    return Err(Fault::new(
                        "java/security/NoSuchAlgorithmException",
                        self.text(first()?)?,
                    ));
                }
                let service = self.new_object(m.class)?;
                self.put(service, "algorithm", first()?)?;
                service
            }
            (MAC | GENERATOR | CIPHER | KEY | FACTORY, "getAlgorithm") => self.field(this, "algorithm"),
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
            (DES_SPEC, "<init>") => {
                let start = args.get(1).copied().unwrap_or(Int(0)).int()? as usize;
                let key = self.bytes(first()?)?.get(start..start.saturating_add(8))
                    .ok_or_else(||Fault::new("java/security/InvalidKeyException","DES requires 8 bytes"))?;
                self.object_mut(this)?.data = Data::Bytes(key.to_vec());
                Null
            }
            (FACTORY, "generateSecret") => {
                let spec = first()?;
                if self.vm.heap.class(spec)? != DES_SPEC {
                    return Err(Fault::new("java/security/spec/InvalidKeySpecException","expected DESKeySpec"));
                }
                let mut bytes = self.bytes(spec)?.to_vec();
                for byte in &mut bytes {
                    if byte.count_ones().is_multiple_of(2) { *byte ^= 1; }
                }
                let key = self.allocate(KEY, Data::Bytes(bytes))?;
                self.put(key,"algorithm",self.field(this,"algorithm"))?;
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
            (DES_SPEC, "getKey") | (KEY, "getEncoded") | (PARAMETERS | IV, "getIV") => {
                self.allocate("[B", Data::Bytes(self.bytes(this)?.to_vec()))?
            }
            (IV, "<init>") => {
                self.object_mut(this)?.data = Data::Bytes(self.digest_slice(args)?.to_vec());
                Null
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
            (CIPHER, "init") if self.rsa_cipher(this) => {
                if first()? != Int(1) || self.vm.heap.class(arg(args,1)?)? != "java/security/interfaces/RSAPublicKey" {
                    return Err(Fault::new("java/security/InvalidKeyException","RSA encryption requires a public key"));
                }
                self.put(this,"key",arg(args,1)?)?;
                self.put(this,"mode",Int(1))?;
                Null
            }
            (CIPHER, "doFinal") if self.rsa_cipher(this) => {
                use rsa::pkcs8::DecodePublicKey;
                let key=self.field(this,"key");
                if key==Null{return Err(Fault::new("java/lang/IllegalStateException","cipher requires initialization"));}
                let key=rsa::PublicKey::from_public_key_der(self.bytes(key)?).map_err(|_|Fault::new("java/security/InvalidKeyException","invalid RSA key"))?;
                self.charge(4096)?;
                let output=key.pkcs1v15_encrypt(self.digest_slice(args)?).map_err(|e|Fault::new("javax/crypto/IllegalBlockSizeException",e.to_string()))?;
                self.allocate("[B",Data::Bytes(output))?
            }
            (CIPHER, "init") if args.len() >= 3 => {
                let key = arg(args, 1)?;
                let spec = arg(args, 2)?;
                if !matches!(first()?.int()?, 1 | 2) {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "unsupported cipher mode",
                    ));
                }
                let algorithm = self.text(self.field(this, "algorithm"))?.to_ascii_uppercase();
                if algorithm == DES {
                    if !self.is_instance(key, KEY)? || self.bytes(key)?.len()!=8
                        || !self.text(self.field(key,"algorithm"))?.eq_ignore_ascii_case("DES") {
                        return Err(Fault::new("java/security/InvalidKeyException","expected an 8-byte DES key"));
                    }
                    if self.vm.heap.class(spec)? != IV || self.bytes(spec)?.len()!=8 {
                        return Err(Fault::new("java/security/InvalidAlgorithmParameterException","DES requires an 8-byte IV"));
                    }
                } else if !self.is_instance(key, KEY)?
                    || !self
                        .text(self.field(key, "algorithm"))?
                        .eq_ignore_ascii_case("AES")
                    || !matches!(self.bytes(key)?.len(), 16 | 24 | 32)
                {
                    return Err(invalid_key());
                } else if algorithm != "AES/GCM/NOPADDING" {
                    if self.vm.heap.class(spec)? != IV || self.bytes(spec)?.len() != 16 {
                        return Err(Fault::new(
                            "java/security/InvalidAlgorithmParameterException",
                            "AES requires 16-byte IV",
                        ));
                    }
                    self.put(this, "position", Value::Long(0))?;
                    self.object_mut(this)?.data = Data::Bytes(self.bytes(spec)?.to_vec());
                } else if self.vm.heap.class(spec)? != PARAMETERS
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
            (CIPHER, "getBlockSize") => Int(if self.text(self.field(this,"algorithm"))?.eq_ignore_ascii_case(DES){8}else{16}),
            (CIPHER, "getIV") => {
                let spec = self.field(this, "spec");
                if spec == Null {
                    Null
                } else {
                    self.allocate("[B", Data::Bytes(self.bytes(spec)?.to_vec()))?
                }
            }
            (CIPHER, "update" | "doFinal" | "getOutputSize")
                if self.field(this, "position") != Null =>
            {
                if m.name == "getOutputSize" {
                    first()?
                } else {
                    self.stream_cipher(this, m, args)?
                }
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
                let des = self.text(self.field(this,"algorithm"))?.eq_ignore_ascii_case(DES);
                if des {
                    let length = if args.is_empty() { 0 } else { self.digest_slice(args)?.len() };
                    self.charge(length * 8 + 128)?;
                }
                let input = if args.is_empty() { &[][..] } else { self.digest_slice(args)? };
                if des {
                    let output = des::cbc(self.bytes(key)?, self.bytes(spec)?, input, mode==Int(1))?;
                    return self.allocate("[B",Data::Bytes(output)).map(Some);
                }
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
    fn streaming_modes_keep_feedback_across_updates() {
        let key = 0x2b7e151628aed2a6abf7158809cf4f3cu128.to_be_bytes();
        let input = 0x6bc1bee22e409f96e93d7e117393172au128.to_be_bytes();
        for (algorithm, iv, expected) in [
            (
                "AES/CTR/NoPadding",
                0xf0f1f2f3f4f5f6f7f8f9fafbfcfdfeffu128,
                0x874d6191b620e3261bef6864990db6ceu128,
            ),
            (
                "AES/CFB8/NoPadding",
                0x000102030405060708090a0b0c0d0e0fu128,
                0x3b79424c9c0dd436bace9e0ed4586a4fu128,
            ),
        ] {
            let mut state = iv.to_be_bytes();
            let mut bytes = input;
            for (i, chunk) in bytes.chunks_mut(5).enumerate() {
                crypt_stream(&key, &mut state, (i * 5) as u64, algorithm, true, chunk).unwrap();
            }
            assert_eq!(bytes, expected.to_be_bytes());
            let mut state = iv.to_be_bytes();
            for (i, chunk) in bytes.chunks_mut(3).enumerate() {
                crypt_stream(&key, &mut state, (i * 3) as u64, algorithm, false, chunk).unwrap();
            }
            assert_eq!(bytes, input);
        }
    }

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
