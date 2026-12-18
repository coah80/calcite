use super::*;
use std::time::Instant;

struct Prefix {
    address: IpAddr,
    bits: u8,
}

impl Prefix {
    fn parse(input: &str) -> Option<Self> {
        let (address, bits) = input
            .split_once('/')
            .map_or((input, None), |(a, b)| (a, Some(b)));
        let address = address.parse::<IpAddr>().ok()?;
        let size = if address.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            Some(n) => n.parse().ok()?,
            None => size,
        };
        (bits <= size).then_some(Self { address, bits })
    }
    fn contains(&self, ip: IpAddr) -> bool {
        let matching = match (ip, self.address) {
            (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a) ^ u32::from(b)).leading_zeros(),
            (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a) ^ u128::from(b)).leading_zeros(),
            _ => return false,
        };
        matching >= u32::from(self.bits)
    }
}

pub(super) struct Proxy {
    trusted: Vec<Prefix>,
    routes: HashMap<SocketAddr, (SocketAddr, Instant)>,
}

impl Proxy {
    pub(super) fn input<'a>(
        &mut self,
        from: SocketAddr,
        bytes: &'a [u8],
        now: Instant,
    ) -> Option<(SocketAddr, &'a [u8])> {
        if !self.trusted.iter().any(|p| p.contains(from.ip()))
            || bytes.get(..13)? != b"\r\n\r\n\0\r\nQUIT\n\x21"
        {
            return None;
        }
        let total = u16::from_be_bytes(bytes.get(14..16)?.try_into().ok()?) as usize;
        let header = bytes.get(16..16 + total)?;
        let (ip, offset) = match bytes[13] {
            0x12 if header.len() >= 12 => {
                (IpAddr::from(<[u8; 4]>::try_from(&header[..4]).ok()?), 8)
            }
            0x22 if header.len() >= 36 => {
                (IpAddr::from(<[u8; 16]>::try_from(&header[..16]).ok()?), 32)
            }
            _ => return None,
        };
        let address = SocketAddr::new(ip, u16::from_be_bytes([header[offset], header[offset + 1]]));
        if self.routes.len() >= 4096 && !self.routes.contains_key(&address) {
            self.routes
                .retain(|_, (_, last)| now.duration_since(*last).as_secs() < 60);
            if self.routes.len() >= 4096 {
                return None;
            }
        }
        self.routes.insert(address, (from, now));
        Some((address, &bytes[16 + total..]))
    }

    pub(super) fn relay(&self, address: SocketAddr) -> Option<SocketAddr> {
        self.routes
            .get(&address)
            .filter(|(_, t)| t.elapsed().as_secs() < 60)
            .map(|(a, _)| *a)
    }
}

impl Execution<'_> {
    pub(super) fn mux_proxy(&mut self, name: &str, args: &[Value]) -> Result<Value> {
        let parse = |i| -> Result<SocketAddr> {
            let ip = self
                .text(arg(args, i)?)
                .unwrap_or("0.0.0.0")
                .parse()
                .map_err(|_| Fault::invalid("invalid ICE address"))?;
            let port = u16::try_from(arg(args, i + 1)?.int()?)
                .map_err(|_| Fault::invalid("invalid ICE port"))?;
            Ok(SocketAddr::new(ip, port))
        };
        let key = (self.principal, parse(0)?);
        if name == "proxyRelayNative" {
            let remote = parse(2)?;
            return match self
                .vm
                .network
                .rtc
                .proxies
                .get(&key)
                .and_then(|proxy| proxy.relay(remote))
            {
                Some(addr) => self.string(addr.to_string()),
                None => Ok(Null),
            };
        }
        let mut trusted = Vec::new();
        if arg(args, 2)? != Null {
            for &item in self.vm.heap.values(args[2])?.iter() {
                let Some(prefix) = Prefix::parse(self.text(item)?) else {
                    return Ok(Int(-1));
                };
                trusted.push(prefix);
            }
        }
        if trusted.is_empty() {
            self.vm.network.rtc.proxies.remove(&key);
        } else {
            self.vm.network.rtc.proxies.insert(
                key,
                Proxy {
                    trusted,
                    routes: HashMap::new(),
                },
            );
        }
        Ok(Int(0))
    }
}
