use crate::Identity;
use calcite_java_core::base64::{decode, encode};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use sha2::{Digest, Sha256};
use std::{
    io::{Error, Result},
    net::SocketAddr,
};
use x509_cert::der::Decode;

pub fn pem_identity(cert: &str, key: &str) -> Result<Identity> {
    fn der(input: &str, label: &str) -> Result<Vec<u8>> {
        input
            .split_once(&format!("-----BEGIN {label}-----"))
            .and_then(|(_, s)| s.split_once(&format!("-----END {label}-----")))
            .and_then(|(s, _)| decode(&s.split_ascii_whitespace().collect::<String>()))
            .ok_or_else(|| Error::other("invalid PEM"))
    }
    let certificate = der(cert, "CERTIFICATE")?;
    let key = if key.contains("BEGIN EC PRIVATE KEY") {
        p256::SecretKey::from_sec1_der(&der(key, "EC PRIVATE KEY")?).map_err(Error::other)?
    } else {
        p256::SecretKey::from_pkcs8_der(&der(key, "PRIVATE KEY")?).map_err(Error::other)?
    };
    let parsed = x509_cert::Certificate::from_der(&certificate).map_err(Error::other)?;
    if parsed
        .tbs_certificate()
        .subject_public_key_info()
        .subject_public_key
        .as_bytes()
        != Some(key.public_key().to_sec1_bytes().as_ref())
    {
        return Err(Error::other("DTLS key does not match certificate"));
    }
    Ok(Identity {
        certificate,
        private_key: key
            .to_pkcs8_der()
            .map_err(Error::other)?
            .as_bytes()
            .to_vec(),
    })
}

pub fn fingerprint(cert: &[u8]) -> String {
    Sha256::digest(cert)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn candidate(addr: SocketAddr) -> String {
    format!(
        "candidate:1 1 UDP 2130706431 {} {} typ host",
        addr.ip(),
        addr.port()
    )
}

pub fn parse_candidate(line: &str) -> Option<SocketAddr> {
    let mut fields = line
        .trim_start_matches("a=")
        .strip_prefix("candidate:")?
        .split_ascii_whitespace();
    fields.next()?;
    if fields.next()? != "1" || !fields.next()?.eq_ignore_ascii_case("UDP") {
        return None;
    }
    fields.next()?.parse::<u32>().ok()?;
    let addr = SocketAddr::new(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
    if fields.next()? != "typ"
        || !matches!(fields.next()?, "host" | "srflx" | "prflx" | "relay")
        || addr.port() == 0
        || addr.ip().is_unspecified()
        || addr.ip().is_multicast()
    {
        return None;
    }
    Some(addr)
}

pub struct Description {
    pub ufrag: String,
    pub password: String,
    pub fingerprint: String,
    pub mid: String,
    pub setup: String,
    pub candidates: Vec<SocketAddr>,
    pub port: u16,
    pub max: u32,
}

fn credentials(s: &str, min: usize) -> bool {
    (min..=256).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/".contains(&c))
}

impl Description {
    pub fn local(addr: SocketAddr, identity: &Identity, max: u32) -> Result<Self> {
        let mut bytes = [0; 30];
        getrandom::fill(&mut bytes).map_err(Error::other)?;
        Ok(Self {
            ufrag: encode(&bytes[..6]),
            password: encode(&bytes[6..]),
            fingerprint: fingerprint(&identity.certificate),
            mid: "0".into(),
            setup: "actpass".into(),
            candidates: vec![addr],
            port: 5000,
            max,
        })
    }
    pub fn set_credentials(&mut self, ufrag: &str, password: &str) -> Result<()> {
        if !credentials(ufrag, 4) || !credentials(password, 22) {
            return Err(Error::other("invalid ICE credentials"));
        }
        self.ufrag = ufrag.into();
        self.password = password.into();
        Ok(())
    }
    pub fn parse(s: &str) -> Result<Self> {
        let bad = || Error::other("invalid WebRTC data channel SDP");
        if s.len()>262144 || !s.lines().any(|l|matches!(l.split_ascii_whitespace().collect::<Vec<_>>().as_slice(),["m=application",p,"UDP/DTLS/SCTP","webrtc-datachannel"] if p.parse::<u16>().is_ok_and(|v|v!=0))){return Err(bad());}
        let attr = |tag: &str| s.lines().find_map(|l| l.strip_prefix(tag)).map(str::trim);
        let ufrag = attr("a=ice-ufrag:").ok_or_else(bad)?;
        let password = attr("a=ice-pwd:").ok_or_else(bad)?;
        let (alg, fp) = attr("a=fingerprint:")
            .and_then(|f| f.split_once(' '))
            .ok_or_else(bad)?;
        let setup = attr("a=setup:").ok_or_else(bad)?;
        let mid = attr("a=mid:").unwrap_or("0");
        if !credentials(ufrag, 4)
            || !credentials(password, 22)
            || !alg.eq_ignore_ascii_case("sha-256")
            || fp.len() != 95
            || fp
                .split(':')
                .any(|b| b.len() != 2 || !b.bytes().all(|c| c.is_ascii_hexdigit()))
            || !matches!(setup, "actpass" | "active" | "passive")
            || mid.is_empty()
            || mid.len() > 64
            || !mid.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(bad());
        }
        let port = attr("a=sctp-port:")
            .and_then(|s| s.parse().ok())
            .filter(|&p| p != 0)
            .ok_or_else(bad)?;
        let max = attr("a=max-message-size:")
            .unwrap_or("65536")
            .parse()
            .map_err(|_| bad())?;
        Ok(Self {
            ufrag: ufrag.into(),
            password: password.into(),
            fingerprint: fp.to_ascii_uppercase(),
            mid: mid.into(),
            setup: setup.into(),
            candidates: s.lines().filter_map(parse_candidate).take(32).collect(),
            port,
            max,
        })
    }
    pub fn render(&self, session: u64) -> String {
        let Self {
            mid,
            setup,
            ufrag,
            password,
            fingerprint,
            port,
            max,
            ..
        } = self;
        let addr = self.candidates[0];
        let family = if addr.is_ipv4() { "IP4" } else { "IP6" };
        let mut s = format!(
            "v=0\r\no=- {session} 2 IN {family} {}\r\ns=-\r\nt=0 0\r\na=group:BUNDLE {mid}\r\nm=application {} UDP/DTLS/SCTP webrtc-datachannel\r\nc=IN {family} {}\r\na=mid:{mid}\r\na=ice-ufrag:{ufrag}\r\na=ice-pwd:{password}\r\na=fingerprint:sha-256 {fingerprint}\r\na=setup:{setup}\r\na=sctp-port:{port}\r\na=max-message-size:{max}\r\n",
            addr.ip(),
            addr.port(),
            addr.ip()
        );
        for addr in &self.candidates {
            s.push_str(&format!("a={}\r\n", candidate(*addr)));
        }
        s.push_str("a=end-of-candidates\r\n");
        s
    }
}
