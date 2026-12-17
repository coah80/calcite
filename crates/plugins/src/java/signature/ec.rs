use super::*;
use bigdecimal::num_bigint::BigUint;
use p256::elliptic_curve::sec1::ToSec1Point;

pub(super) const AGREEMENT: &str = "javax/crypto/KeyAgreement";
pub(super) const PARAMETERS: &str = "java/security/AlgorithmParameters";
pub(super) const SPEC: &str = "java/security/spec/ECParameterSpec";
const CURVE: &str = "java/security/spec/EllipticCurve";
const FIELD: &str = "java/security/spec/ECField";
const PRIME: &str = "java/security/spec/ECFieldFp";
const POINT: &str = "java/security/spec/ECPoint";
const EC_KEY: &str = "java/security/interfaces/ECKey";
const EC_PUBLIC: &str = "java/security/interfaces/ECPublicKey";
const EC_PRIVATE: &str = "java/security/interfaces/ECPrivateKey";

pub(super) fn native(name: &str) -> bool {
    matches!(
        name,
        AGREEMENT
            | PARAMETERS
            | SPEC
            | CURVE
            | FIELD
            | PRIME
            | POINT
            | EC_KEY
            | EC_PUBLIC
            | EC_PRIVATE
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (PRIME, FIELD)
            | (EC_PUBLIC, PUBLIC | EC_KEY)
            | (EC_PRIVATE, PRIVATE | EC_KEY)
            | (SPEC, "java/security/spec/AlgorithmParameterSpec")
    )
}

pub(super) fn agree(private: &[u8], public: &[u8]) -> Result<Vec<u8>> {
    macro_rules! derive {
        ($curve:ident,$key:expr) => {{
            let peer = $curve::PublicKey::from_public_key_der(public).map_err(invalid_key)?;
            let secret = $curve::ecdh::diffie_hellman($key.to_nonzero_scalar(), peer.as_affine());
            Ok(secret.raw_secret_bytes().to_vec())
        }};
    }
    if let Ok(key) = p384::SecretKey::from_pkcs8_der(private) {
        derive!(p384, key)
    } else {
        derive!(
            p256,
            p256::SecretKey::from_pkcs8_der(private).map_err(invalid_key)?
        )
    }
}

fn coordinates(key: &[u8]) -> Result<Vec<u8>> {
    if let Ok(key) = p384::PublicKey::from_public_key_der(key) {
        Ok(key.to_sec1_point(false).as_bytes().to_vec())
    } else {
        Ok(p256::PublicKey::from_public_key_der(key)
            .map_err(invalid_key)?
            .to_sec1_point(false)
            .as_bytes()
            .to_vec())
    }
}

fn scalar(key: &[u8]) -> Result<Vec<u8>> {
    if let Ok(key) = p384::SecretKey::from_pkcs8_der(key) {
        Ok(key.to_bytes().to_vec())
    } else {
        Ok(p256::SecretKey::from_pkcs8_der(key)
            .map_err(invalid_key)?
            .to_bytes()
            .to_vec())
    }
}

fn invalid_params() -> Fault {
    Fault::new(
        "java/security/InvalidAlgorithmParameterException",
        "unsupported EC parameters",
    )
}

impl Execution<'_> {
    pub(super) fn ec_bits(&self, spec: Value) -> Result<i32> {
        let bits = match spec {
            Value::Int(n) => n,
            _ if self.vm.heap.class(spec)? == SPEC => self
                .field(self.field(self.field(spec, "curve"), "field"), "size")
                .int()?,
            _ => match self.text(self.field(spec, "curve"))? {
                "secp256r1" | "prime256v1" | "1.2.840.10045.3.1.7" | "NIST P-256" => 256,
                "secp384r1" | "1.3.132.0.34" | "NIST P-384" => 384,
                _ => return Err(invalid_params()),
            },
        };
        if !matches!(bits, 256 | 384) {
            return Err(invalid_params());
        }
        Ok(bits)
    }

    fn ec_value(
        &mut self,
        class: &str,
        fields: &[&str],
        values: &[Value],
        this: Value,
    ) -> Result<Value> {
        let value = if this == Value::Null {
            self.new_object(class)?
        } else {
            this
        };
        let mut identity = String::new();
        for (i, name) in fields.iter().enumerate() {
            let item = arg(values, i)?;
            self.put(value, name, item)?;
            if class != SPEC {
                identity.push_str(self.text(item)?);
                identity.push(':');
            }
        }
        if class != SPEC {
            self.object_mut(value)?.data = Data::Text(identity);
        }
        if class == PRIME {
            let p = self
                .text(values[0])?
                .parse::<BigUint>()
                .map_err(|_| invalid_params())?;
            self.put(value, "size", Value::Int(p.bits() as i32))?;
        }
        Ok(value)
    }

    fn ec_number(&mut self, n: BigUint) -> Result<Value> {
        self.allocate("java/math/BigInteger", Data::Text(n.to_string()))
    }

    fn ec_point(&mut self, encoded: &[u8]) -> Result<Value> {
        let (x, y) = encoded[1..].split_at(encoded.len() / 2);
        let x = self.ec_number(BigUint::from_bytes_be(x))?;
        let y = self.ec_number(BigUint::from_bytes_be(y))?;
        self.ec_value(POINT, &["x", "y"], &[x, y], Value::Null)
    }

    fn ec_parameters(&mut self, bits: i32) -> Result<Value> {
        let (prime, b, order, base) = match bits {
            256 => (
                "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
                "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
                "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
                p256::AffinePoint::GENERATOR
                    .to_sec1_point(false)
                    .as_bytes()
                    .to_vec(),
            ),
            384 => (
                "fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000ffffffff",
                "b3312fa7e23ee7e4988e056be3f82d19181d9c6efe8141120314088f5013875ac656398d8a2ed19d2a85c8edd3ec2aef",
                "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
                p384::AffinePoint::GENERATOR
                    .to_sec1_point(false)
                    .as_bytes()
                    .to_vec(),
            ),
            _ => return Err(invalid_params()),
        };
        let parse = |s: &str| BigUint::parse_bytes(s.as_bytes(), 16).ok_or_else(invalid_params);
        let prime = parse(prime)?;
        let a = self.ec_number(&prime - 3u32)?;
        let p = self.ec_number(prime)?;
        let b = self.ec_number(parse(b)?)?;
        let order = self.ec_number(parse(order)?)?;
        let field = self.ec_value(PRIME, &["p"], &[p], Value::Null)?;
        let curve = self.ec_value(CURVE, &["field", "a", "b"], &[field, a, b], Value::Null)?;
        let generator = self.ec_point(&base)?;
        self.ec_value(
            SPEC,
            &["curve", "generator", "order", "cofactor"],
            &[curve, generator, order, Value::Int(1)],
            Value::Null,
        )
    }

    pub(super) fn ec_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (PARAMETERS, "init") => {
                let bits = self.ec_bits(first()?)?;
                self.put(this, "bits", Value::Int(bits))?;
                Null
            }
            (PARAMETERS, "getParameterSpec") => {
                let bits = self.field(this, "bits").int()?;
                match self.text(first()?)? {
                    SPEC => self.ec_parameters(bits)?,
                    EC_SPEC => {
                        let spec = self.new_object(EC_SPEC)?;
                        let name = self.string(format!("secp{bits}r1"))?;
                        self.put(spec, "curve", name)?;
                        spec
                    }
                    _ => return Err(invalid_params()),
                }
            }
            (AGREEMENT, "init") => {
                let private = first()?;
                self.key_bytes(private, PRIVATE)?;
                self.put(this, "private", private)?;
                self.put(this, "peer", Null)?;
                Null
            }
            (AGREEMENT, "doPhase") => {
                if self.field(this, "private") == Null || self.field(this, "peer") != Null {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "ECDH phase out of sequence",
                    ));
                }
                if !arg(args, 1)?.truth() {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "ECDH requires a single phase",
                    ));
                }
                let public = first()?;
                self.key_bytes(public, PUBLIC)?;
                self.put(this, "peer", public)?;
                Null
            }
            (AGREEMENT, "generateSecret") => {
                let peer = self.field(this, "peer");
                if peer == Null {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "ECDH phase incomplete",
                    ));
                }
                self.charge(100_000)?;
                let bytes = agree(self.bytes(self.field(this, "private"))?, self.bytes(peer)?)?;
                let output = match args {
                    [] => self.allocate("[B", Data::Bytes(bytes))?,
                    [array, offset] => {
                        self.write_slice(*array, offset.int()? as usize, &bytes)
                            .map_err(|_| {
                                Fault::new("javax/crypto/ShortBufferException", "short ECDH output")
                            })?;
                        Value::Int(bytes.len() as i32)
                    }
                    _ => {
                        return Err(Fault::new(
                            "java/security/NoSuchAlgorithmException",
                            "unsupported ECDH key type",
                        ));
                    }
                };
                self.put(this, "peer", Null)?;
                output
            }
            (PRIME | POINT | CURVE | SPEC, "<init>") => {
                let fields: &[&str] = match m.class {
                    PRIME => &["p"],
                    POINT => &["x", "y"],
                    CURVE => &["field", "a", "b"],
                    _ => &["curve", "generator", "order", "cofactor"],
                };
                self.ec_value(m.class, fields, args, this)?;
                if m.class == CURVE && args.len() == 4 {
                    self.put(this, "seed", args[3])?;
                }
                Null
            }
            (PUBLIC | PRIVATE | EC_KEY | EC_PUBLIC | EC_PRIVATE, "getParams") => {
                let bits = if self.vm.heap.class(this)? == PUBLIC {
                    coordinates(self.bytes(this)?)?.len() / 2
                } else {
                    scalar(self.bytes(this)?)?.len()
                };
                self.ec_parameters(bits as i32 * 8)?
            }
            (PUBLIC | EC_PUBLIC, "getW") => self.ec_point(&coordinates(self.bytes(this)?)?)?,
            (PRIVATE | EC_PRIVATE, "getS") => {
                self.ec_number(BigUint::from_bytes_be(&scalar(self.bytes(this)?)?))?
            }
            (POINT, "getAffineX") => self.field(this, "x"),
            (POINT, "getAffineY") => self.field(this, "y"),
            (PRIME | FIELD, "getFieldSize") => self.field(this, "size"),
            (PRIME, "getP") => self.field(this, "p"),
            (SPEC, "getCurve") => self.field(this, "curve"),
            (SPEC, "getOrder") => self.field(this, "order"),
            (SPEC, "getGenerator") => self.field(this, "generator"),
            (SPEC, "getCofactor") => self.field(this, "cofactor"),
            (CURVE, "getA") => self.field(this, "a"),
            (CURVE, "getB") => self.field(this, "b"),
            (CURVE, "getSeed") => self.field(this, "seed"),
            (CURVE, "getField") => self.field(this, "field"),
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agreement_is_symmetric_and_rejects_other_curves() {
        macro_rules! pair {
            ($curve:ident) => {{
                let key = $curve::SecretKey::try_generate().unwrap();
                (
                    key.to_pkcs8_der().unwrap(),
                    key.public_key().to_public_key_der().unwrap(),
                )
            }};
        }
        let a = pair!(p256);
        let b = pair!(p256);
        let c = pair!(p384);
        let d = pair!(p384);
        for (left, right, size) in [(&a, &b, 32), (&c, &d, 48)] {
            let shared = agree(left.0.as_bytes(), right.1.as_bytes()).unwrap();
            assert_eq!(shared.len(), size);
            assert_eq!(
                shared,
                agree(right.0.as_bytes(), left.1.as_bytes()).unwrap()
            );
        }
        assert!(agree(a.0.as_bytes(), c.1.as_bytes()).is_err());
        assert!(agree(c.0.as_bytes(), a.1.as_bytes()).is_err());
    }
}
