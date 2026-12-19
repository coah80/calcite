mod ec;
use super::arg;
use bigdecimal::num_bigint::BigUint;
use rsa::traits::PublicKeyParts;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use ec::{AGREEMENT, PARAMETERS};
use p256::{
    ecdsa::{
        SigningKey, VerifyingKey,
        signature::hazmat::{PrehashSigner, PrehashVerifier},
    },
    elliptic_curve::Generate,
    pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey},
};

use super::random::{RANDOM, rng_error};
const SIGNATURE: &str = "java/security/Signature";
const GENERATOR: &str = "java/security/KeyPairGenerator";
const FACTORY: &str = "java/security/KeyFactory";
const PAIR: &str = "java/security/KeyPair";
const PRIVATE: &str = "java/security/PrivateKey";
const RSA_GEN: &str = "java/security/spec/RSAKeyGenParameterSpec";
const RSA_SPEC: &str = "java/security/spec/RSAPublicKeySpec";
const RSA_KEY: &str = "java/security/interfaces/RSAKey";
const RSA_PRIVATE: &str = "java/security/interfaces/RSAPrivateKey";
const RSA_PUBLIC: &str = "java/security/interfaces/RSAPublicKey";
const PUBLIC: &str = "java/security/PublicKey";
const EC_SPEC: &str = "java/security/spec/ECGenParameterSpec";
const PUBLIC_SPEC: &str = "java/security/spec/X509EncodedKeySpec";
const PRIVATE_SPEC: &str = "java/security/spec/PKCS8EncodedKeySpec";
pub(super) const SIGNATURES: [&str; 6] = [
    "SHA1withRSA",
    "SHA256withRSA",
    "SHA256withECDSA",
    "SHA256withECDSAinP1363Format",
    "SHA384withECDSA",
    "SHA384withECDSAinP1363Format",
];
const SIGN_ERROR: &str = "java/security/SignatureException";

pub(super) fn native(class: &str) -> bool {
    ec::native(class)
        || matches!(
            class,
            RANDOM
                | SIGNATURE
                | GENERATOR
                | FACTORY
                | PARAMETERS
                | AGREEMENT
                | PAIR
                | PUBLIC
                | RSA_PUBLIC
                | RSA_PRIVATE
                | RSA_SPEC
                | RSA_GEN
                | RSA_KEY
                | PRIVATE
                | EC_SPEC
                | PUBLIC_SPEC
                | PRIVATE_SPEC
        )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (
            RSA_PUBLIC,
            PUBLIC
                | RSA_KEY
                | "java/security/Key"
                | "java/io/Serializable"
        )
        | (RSA_PRIVATE, PRIVATE | RSA_KEY | "java/security/Key" | "java/io/Serializable")
    ) || name == RSA_SPEC && target == "java/security/spec/KeySpec"
        || name == RSA_GEN && target == "java/security/spec/AlgorithmParameterSpec"
        || ec::assignable(name, target)
        || matches!(
            (name, target),
            (
                PUBLIC,
                "java/security/interfaces/ECPublicKey" | "java/security/interfaces/ECKey"
            ) | (
                PRIVATE,
                "java/security/interfaces/ECPrivateKey" | "java/security/interfaces/ECKey"
            )
        )
        || name == RANDOM && target == "java/util/Random"
        || matches!(target, "java/security/Key" | "java/io/Serializable")
            && matches!(name, PRIVATE | PUBLIC)
        || target == "java/security/spec/AlgorithmParameterSpec" && name == EC_SPEC
        || matches!(
            target,
            "java/security/spec/EncodedKeySpec" | "java/security/spec/KeySpec"
        ) && matches!(name, PRIVATE_SPEC | PUBLIC_SPEC)
}

pub(in crate::java) fn verify_signature(
    der: &[u8],
    digest: &str,
    input: &[u8],
    signature: &[u8],
    rsa_mode: bool,
    p1363: bool,
) -> Result<bool> {
    let hash = super::digest::bytes(digest, input)?;
    if rsa_mode {
        let key = rsa::PublicKey::from_public_key_der(der).map_err(invalid_key)?;
        let valid = match digest {
            "SHA-1" | "SHA1" => key.pkcs1v15_verify_prehash::<sha1::Sha1>(&hash, signature),
            "SHA-384" | "SHA384" => key.pkcs1v15_verify_prehash::<sha2::Sha384>(&hash, signature),
            "SHA-512" | "SHA512" => key.pkcs1v15_verify_prehash::<sha2::Sha512>(&hash, signature),
            _ => key.pkcs1v15_verify_prehash::<sha2::Sha256>(&hash, signature),
        };
        return Ok(valid.is_ok());
    }
    macro_rules! verify_ec {
        ($curve:ident) => {{
            use $curve::ecdsa::{Signature, VerifyingKey};
            let key = VerifyingKey::from_public_key_der(der).map_err(invalid_key)?;
            let parsed = if p1363 {
                Signature::from_slice(signature)
            } else {
                Signature::from_der(signature)
            };
            Ok(parsed.is_ok_and(|sig| key.verify_prehash(&hash, &sig).is_ok()))
        }};
    }
    if p384::PublicKey::from_public_key_der(der).is_ok() {
        verify_ec!(p384)
    } else {
        verify_ec!(p256)
    }
}

fn invalid_key<E>(_: E) -> Fault {
    Fault::new("java/security/InvalidKeyException", "invalid key")
}

impl Execution<'_> {
    fn key_number(&mut self, n: BigUint) -> Result<Value> {
        self.allocate("java/math/BigInteger", Data::Text(n.to_string()))
    }

    fn key_pair(&mut self, public: Value, private: Value) -> Result<Value> {
        let pair = self.new_object(PAIR)?;
        self.put(pair, "public", public)?;
        self.put(pair, "private", private)?;
        Ok(pair)
    }

    fn key_bytes(&self, key: Value, ty: &str) -> Result<&[u8]> {
        if self.vm.heap.class(key)? != ty {
            return Err(invalid_key(()));
        }
        self.bytes(key)
    }

    pub(super) fn signature(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (GENERATOR | FACTORY | SIGNATURE | AGREEMENT | PARAMETERS, "getInstance") => {
                let algorithm = self.text(first()?)?.to_owned();
                let supported = match m.class {
                    SIGNATURE => SIGNATURES
                        .iter()
                        .any(|name| algorithm.eq_ignore_ascii_case(name)),
                    GENERATOR | FACTORY if algorithm.eq_ignore_ascii_case("RSA") => true,
                    AGREEMENT => algorithm.eq_ignore_ascii_case("ECDH"),
                    _ => algorithm.eq_ignore_ascii_case("EC"),
                };
                if !supported || args.len() != 1 {
                    return Err(Fault::new(
                        "java/security/NoSuchAlgorithmException",
                        algorithm,
                    ));
                }
                let value = self.new_object(m.class)?;
                self.put(value, "algorithm", first()?)?;
                Ok(value)
            }
            (EC_SPEC, "<init>") => self.put(this, "curve", first()?).map(|_| Null),
            (EC_SPEC, "getName") => Ok(self.field(this, "curve")),
            (GENERATOR, "initialize") => {
                let bits = if self.text(self.field(this, "algorithm"))?.eq_ignore_ascii_case("RSA") {
                    let (bits, exponent) = if self.vm.heap.class(first()?).ok() == Some(RSA_GEN) {
                        (self.field(first()?, "bits").int()?, self.field(first()?, "exponent"))
                    } else {
                        (first()?.int()?, Null)
                    };
                    if exponent != Null && !self.text(exponent)?.parse::<u32>().is_ok_and(|n| n >= 3 && n % 2 == 1) {
                        return Err(Fault::new("java/security/InvalidAlgorithmParameterException", "invalid RSA public exponent"));
                    }
                    if !(1024..=4096).contains(&bits) || bits % 8 != 0 {
                        return Err(Fault::new("java/security/InvalidParameterException", "unsupported RSA key size"));
                    }
                    self.put(this, "exponent", exponent)?;
                    bits
                } else {
                    self.ec_bits(first()?)?
                };
                self.put(this, "bits", Value::Int(bits))?;
                Ok(Null)
            }
            (GENERATOR, "generateKeyPair" | "genKeyPair") => {
                self.charge(100_000)?;
                let rsa = self.text(self.field(this, "algorithm"))?.eq_ignore_ascii_case("RSA");
                let (private, public) = if rsa {
                    let bits = self.field(this, "bits").int().unwrap_or(2048) as usize;
                    let key = match self.field(this, "exponent") {
                        Null => rsa::PrivateKey::new(&mut getrandom::SysRng, bits),
                        value => {
                            let exponent = rsa::BoxedUint::from_str_radix_vartime(self.text(value)?, 10).map_err(invalid_key)?;
                            rsa::PrivateKey::new_with_exp(&mut getrandom::SysRng, bits, exponent)
                        }
                    }.map_err(invalid_key)?;
                    (key.to_pkcs8_der(), key.to_public_key().to_public_key_der())
                } else if self.field(this, "bits") == Value::Int(384) {
                    let key = p384::ecdsa::SigningKey::try_generate().map_err(rng_error)?;
                    (key.to_pkcs8_der(), key.verifying_key().to_public_key_der())
                } else {
                    let key = SigningKey::try_generate().map_err(rng_error)?;
                    (key.to_pkcs8_der(), key.verifying_key().to_public_key_der())
                };
                let private = private.map_err(invalid_key)?;
                let public = public.map_err(invalid_key)?;
                let private = self.allocate(if rsa { RSA_PRIVATE } else { PRIVATE }, Data::Bytes(private.as_bytes().to_vec()))?;
                let public = self.allocate(if rsa { RSA_PUBLIC } else { PUBLIC }, Data::Bytes(public.as_bytes().to_vec()))?;
                self.key_pair(public, private)
            }
            (PAIR, "<init>") => {
                self.put(this, "public", first()?)?;
                self.put(this, "private", arg(args, 1)?)?;
                Ok(Null)
            }
            (PAIR, "getPublic") => Ok(self.field(this, "public")),
            (PAIR, "getPrivate") => Ok(self.field(this, "private")),
            (RSA_GEN | RSA_SPEC, "<init>") => {
                self.put(this, if m.class == RSA_GEN { "bits" } else { "modulus" }, first()?)?;
                if let Some(&params) = args.get(2) { self.put(this, "params", params)?; }
                self.put(this, "exponent", arg(args, 1)?)?;
                Ok(Null)
            }
            (RSA_SPEC, "getModulus") => Ok(self.field(this, "modulus")),
            (RSA_GEN, "getKeysize") => Ok(self.field(this, "bits")),
            (RSA_GEN, "getKeyParams") => Ok(self.field(this, "params")),
            (RSA_GEN | RSA_SPEC, "getPublicExponent") => Ok(self.field(this, "exponent")),
            (RSA_PUBLIC | RSA_KEY, "getModulus" | "getPublicExponent") => {
                let key = rsa::PublicKey::from_public_key_der(self.key_bytes(this, RSA_PUBLIC)?)
                    .map_err(|_| Fault::new("java/security/InvalidKeyException", "invalid RSA key"))?;
                let bytes = if m.name == "getModulus" { key.n().to_be_bytes() } else { key.e().to_be_bytes() };
                self.key_number(BigUint::from_bytes_be(&bytes))
            }
            (PUBLIC_SPEC | PRIVATE_SPEC, "<init>") => {
                let bytes = self.bytes(first()?)?.to_owned();
                self.vm.heap.reserve(bytes.len())?;
                self.object_mut(this)?.data = Data::Bytes(bytes);
                Ok(Null)
            }
            (FACTORY, "generatePublic" | "generatePrivate") => {
                let class = if m.name == "generatePrivate" {
                    PRIVATE
                } else {
                    PUBLIC
                };
                let spec = if class == PRIVATE {
                    PRIVATE_SPEC
                } else {
                    PUBLIC_SPEC
                };
                if self.text(self.field(this, "algorithm"))?.eq_ignore_ascii_case("RSA") {
                    let bad = || Fault::new("java/security/spec/InvalidKeySpecException", "invalid RSA public key");
                    let input = first()?;
                    if class != PUBLIC {
                        return Err(bad());
                    }
                    let key = if self.vm.heap.class(input)? == RSA_SPEC {
                        let number = |field| {
                            let digits = self.text(self.field(input, field))?;
                            if digits.len() > 2500 {
                                return Err(bad());
                            }
                            rsa::BoxedUint::from_str_radix_vartime(digits, 10).map_err(|_| bad())
                        };
                        rsa::PublicKey::new(number("modulus")?, number("exponent")?).map_err(|_| bad())?
                    } else {
                        rsa::PublicKey::from_public_key_der(self.key_bytes(input, spec)?).map_err(|_| bad())?
                    };
                    let der = key.to_public_key_der().map_err(|_| bad())?;
                    return self.allocate(RSA_PUBLIC, Data::Bytes(der.as_bytes().to_vec())).map(Some);
                }
                let bytes = self.key_bytes(first()?, spec)?;
                let valid = if class == PRIVATE {
                    SigningKey::from_pkcs8_der(bytes).is_ok()
                        || p384::ecdsa::SigningKey::from_pkcs8_der(bytes).is_ok()
                } else {
                    VerifyingKey::from_public_key_der(bytes).is_ok()
                        || p384::ecdsa::VerifyingKey::from_public_key_der(bytes).is_ok()
                };
                if !valid {
                    return Err(invalid_key(()));
                }
                self.allocate(class, Data::Bytes(bytes.to_owned()))
            }
            (RSA_PUBLIC | RSA_PRIVATE | PUBLIC | PRIVATE | PUBLIC_SPEC | PRIVATE_SPEC, "getEncoded") => {
                self.allocate("[B", Data::Bytes(self.bytes(this)?.to_vec()))
            }
            (RSA_PUBLIC | PUBLIC | PUBLIC_SPEC, "getFormat") => self.string("X.509"),
            (RSA_PRIVATE | PRIVATE | PRIVATE_SPEC, "getFormat") => self.string("PKCS#8"),
            (RSA_PUBLIC | RSA_PRIVATE | PUBLIC | PRIVATE, "getAlgorithm") if matches!(self.vm.heap.class(this)?, RSA_PUBLIC | RSA_PRIVATE) => {
                self.string("RSA")
            }
            (PRIVATE | PUBLIC, "getAlgorithm") => self.string("EC"),
            (SIGNATURE | GENERATOR | FACTORY | PARAMETERS | AGREEMENT, "getAlgorithm") => {
                Ok(self.field(this, "algorithm"))
            }
            (SIGNATURE, "initSign" | "initVerify") => {
                self.key_bytes(
                    first()?,
                    if self
                        .text(self.field(this, "algorithm"))?
                        .to_ascii_uppercase()
                        .ends_with("RSA")
                    {
                        if m.name == "initSign" { RSA_PRIVATE } else { RSA_PUBLIC }
                    } else if m.name == "initSign" {
                        PRIVATE
                    } else {
                        PUBLIC
                    },
                )?;
                self.put(this, "key", first()?)?;
                self.object_mut(this)?.data = Data::Bytes(Vec::new());
                Ok(Null)
            }
            (SIGNATURE, "update") => {
                if self.field(this, "key") == Null {
                    return Err(Fault::new(SIGN_ERROR, "signature is uninitialized"));
                }
                let input = self.digest_input(args)?;
                self.charge(input.len() / 8)?;
                self.stream_write(this, &input)?;
                Ok(Null)
            }
            (SIGNATURE, "sign" | "verify") if m.name == "verify" || args.is_empty() => {
                let key = self.field(this, "key");
                if key == Null {
                    return Err(Fault::new(SIGN_ERROR, "signature is uninitialized"));
                }
                self.charge(100_000)?;
                let algorithm = self
                    .text(self.field(this, "algorithm"))?
                    .to_ascii_uppercase();
                let p1363 = algorithm.ends_with("INP1363FORMAT");
                let input =
                    std::mem::replace(&mut self.object_mut(this)?.data, Data::Bytes(Vec::new()));
                let Data::Bytes(input) = input else {
                    return Err(Fault::new(SIGN_ERROR, "signature is uninitialized"));
                };
                let (digest, scheme) = algorithm
                    .split_once("WITH")
                    .ok_or_else(|| invalid_key(()))?;
                let signing = m.name == "sign";
                if !signing {
                    let der = self.key_bytes(key, if scheme == "RSA" { RSA_PUBLIC } else { PUBLIC })?;
                    let bytes = self.digest_slice(args)?;
                    let valid = verify_signature(der, digest, &input, bytes, scheme == "RSA", p1363)?;
                    return Ok(Some(valid.into()));
                }
                let hash = super::digest::bytes(digest, &input)?;
                if scheme == "RSA" {
                    let key = rsa::PrivateKey::from_pkcs8_der(self.key_bytes(key, RSA_PRIVATE)?).map_err(invalid_key)?;
                    let signature = match digest {
                        "SHA1" => key.pkcs1v15_sign_prehash::<sha1::Sha1>(&hash),
                        "SHA256" => key.pkcs1v15_sign_prehash::<sha2::Sha256>(&hash),
                        _ => return Err(Fault::new(SIGN_ERROR, "unsupported RSA digest")),
                    }.map_err(|_| Fault::new(SIGN_ERROR, "signing failed"))?;
                    return self.allocate("[B", Data::Bytes(signature)).map(Some);
                }
                let der = self.key_bytes(key, PRIVATE)?;
                macro_rules! operate {
                    ($curve:ident) => {{
                        use $curve::ecdsa::{Signature, SigningKey};
                        let key = SigningKey::from_pkcs8_der(der).map_err(invalid_key)?;
                        let signature: Signature = key
                            .sign_prehash(&hash)
                            .map_err(|_| Fault::new(SIGN_ERROR, "signing failed"))?;
                        let bytes = if p1363 {
                            signature.to_bytes().to_vec()
                        } else {
                            signature.to_der().as_bytes().to_vec()
                        };
                        self.allocate("[B", Data::Bytes(bytes))
                    }};
                }
                if p384::SecretKey::from_pkcs8_der(der).is_ok() {
                    operate!(p384)
                } else {
                    operate!(p256)
                }
            }
            _ => return self.ec_api(m, this, args),
        }?;
        Ok(Some(value))
    }
}
