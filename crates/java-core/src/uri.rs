const L_DIGIT: u64 = 0x3FF000000000000;
const H_UPALPHA: u64 = 0x7FFFFFE;
const H_LOWALPHA: u64 = 0x7FFFFFE00000000;
const H_ALPHA: u64 = H_LOWALPHA | H_UPALPHA;
const L_ALPHANUM: u64 = L_DIGIT;
const H_ALPHANUM: u64 = H_ALPHA;
const L_HEX: u64 = L_DIGIT;
const H_HEX: u64 = 0x7E0000007E;
const L_MARK: u64 = 0x678200000000;
const H_MARK: u64 = 0x4000000080000000;
const L_UNRESERVED: u64 = L_ALPHANUM | L_MARK;
const H_UNRESERVED: u64 = H_ALPHANUM | H_MARK;
const L_RESERVED: u64 = 0xAC00985000000000;
const H_RESERVED: u64 = 0x28000001;
const L_ESCAPED: u64 = 1;
const L_URIC: u64 = L_RESERVED | L_UNRESERVED | L_ESCAPED;
const H_URIC: u64 = H_RESERVED | H_UNRESERVED;
const L_PCHAR: u64 = L_UNRESERVED | L_ESCAPED | 0x2400185000000000;
const H_PCHAR: u64 = H_UNRESERVED | 0x1;
const L_PATH: u64 = L_PCHAR | 0x800800000000000;
const H_PATH: u64 = H_PCHAR;
const L_DASH: u64 = 0x200000000000;
const L_DOT: u64 = 0x400000000000;
const L_USERINFO: u64 = L_UNRESERVED | L_ESCAPED | 0x2C00185000000000;
const H_USERINFO: u64 = H_UNRESERVED;
const L_REG_NAME: u64 = L_UNRESERVED | L_ESCAPED | 0x2C00185000000000;
const H_REG_NAME: u64 = H_UNRESERVED | 0x1;
const L_SERVER: u64 = L_USERINFO | L_ALPHANUM | L_DASH | 0x400400000000000;
const H_SERVER: u64 = H_USERINFO | H_ALPHANUM | 0x28000001;
const L_SERVER_PERCENT: u64 = L_SERVER | 0x2000000000;
const H_SERVER_PERCENT: u64 = H_SERVER;
const L_SCHEME: u64 = L_DIGIT | 0x680000000000;
const H_SCHEME: u64 = H_ALPHA;
const L_SCOPE_ID: u64 = L_ALPHANUM | 0x400000000000;
const H_SCOPE_ID: u64 = H_ALPHANUM | 0x80000000;
const SPACE_CHARS: [u16; 12] = [0x20, 0xA0, 0x1680, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000, 0x2000, 0x2005, 0x200A, 0x2009];

pub struct UriError {
    reason: String,
    index: Option<usize>,
}

impl UriError {
    pub fn message(&self, input: &str) -> String {
        match self.index {
            Some(index) => format!("{} at index {index}: {input}", self.reason),
            None => format!("{}: {input}", self.reason),
        }
    }
}

type Parsed<T> = Result<T, UriError>;

pub fn scheme(input: &str) -> Parsed<Option<String>> {
    let parser = Parser { input: input.encode_utf16().collect(), ipv6_bytes: 0 };
    parser.parse()
}

fn fail<T>(reason: impl Into<String>, index: usize) -> Parsed<T> {
    Err(UriError { reason: reason.into(), index: Some(index) })
}

fn fail_expecting<T>(expected: &str, index: usize) -> Parsed<T> {
    fail(format!("Expected {expected}"), index)
}

fn matches(unit: u16, low: u64, high: u64) -> bool {
    match unit {
        0 => false,
        1..64 => (1u64 << unit) & low != 0,
        64..128 => (1u64 << (unit - 64)) & high != 0,
        _ => false,
    }
}

fn space_or_control(unit: u16) -> bool {
    (0x2000..=0x200A).contains(&unit) || SPACE_CHARS.contains(&unit) || unit <= 0x1F || (0x7F..=0x9F).contains(&unit)
}

struct Parser {
    input: Vec<u16>,
    ipv6_bytes: usize,
}

impl Parser {
    fn len(&self) -> usize {
        self.input.len()
    }

    fn at(&self, start: usize, end: usize, unit: char) -> bool {
        start < end && self.input[start] == unit as u16
    }

    fn at_str(&self, start: usize, end: usize, text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        units.len() <= end.saturating_sub(start) && self.input[start..start + units.len()] == units[..]
    }

    fn skip(&self, start: usize, end: usize, unit: char) -> usize {
        if self.at(start, end, unit) { start + 1 } else { start }
    }

    fn scan_until(&self, start: usize, end: usize, error: &str, stop: &str) -> Option<usize> {
        let mut p = start;
        while p < end {
            let unit = self.input[p];
            if error.encode_utf16().any(|other| other == unit) {
                return None;
            }
            if stop.encode_utf16().any(|other| other == unit) {
                break;
            }
            p += 1;
        }
        Some(p)
    }

    fn scan_to(&self, start: usize, end: usize, stop: &str) -> usize {
        self.scan_until(start, end, "", stop).unwrap_or(start)
    }

    fn scan_escape(&self, start: usize, end: usize, unit: u16) -> Parsed<usize> {
        if unit == u16::from(b'%') {
            if start + 3 <= end && matches(self.input[start + 1], L_HEX, H_HEX) && matches(self.input[start + 2], L_HEX, H_HEX) {
                return Ok(start + 3);
            }
            return fail("Malformed escape pair", start);
        }
        if unit > 128 && !space_or_control(unit) {
            return Ok(start + 1);
        }
        Ok(start)
    }

    fn scan(&self, start: usize, end: usize, low: u64, high: u64) -> Parsed<usize> {
        let mut p = start;
        while p < end {
            let unit = self.input[p];
            if matches(unit, low, high) {
                p += 1;
                continue;
            }
            if low & L_ESCAPED != 0 {
                let q = self.scan_escape(p, end, unit)?;
                if q > p {
                    p = q;
                    continue;
                }
            }
            break;
        }
        Ok(p)
    }

    fn check_chars(&self, start: usize, end: usize, low: u64, high: u64, what: &str) -> Parsed<()> {
        let p = self.scan(start, end, low, high)?;
        if p < end {
            return fail(format!("Illegal character in {what}"), p);
        }
        Ok(())
    }

    fn parse(mut self) -> Parsed<Option<String>> {
        let n = self.len();
        let mut scheme = None;
        let found = self.scan_until(0, n, "/?#", ":");
        let mut p = match found {
            Some(p) if self.at(p, n, ':') => {
                if p == 0 {
                    return fail_expecting("scheme name", 0);
                }
                self.check_chars(0, 1, 0, H_ALPHA, "scheme name")?;
                self.check_chars(1, p, L_SCHEME, H_SCHEME, "scheme name")?;
                scheme = Some(String::from_utf16_lossy(&self.input[..p]));
                let p = p + 1;
                if self.at(p, n, '/') {
                    self.parse_hierarchical(p, n)?
                } else {
                    let q = self.scan_to(p, n, "#");
                    if q <= p {
                        return fail_expecting("scheme-specific part", p);
                    }
                    self.check_chars(p, q, L_URIC, H_URIC, "opaque part")?;
                    q
                }
            }
            _ => self.parse_hierarchical(0, n)?,
        };
        if self.at(p, n, '#') {
            self.check_chars(p + 1, n, L_URIC, H_URIC, "fragment")?;
            p = n;
        }
        if p < n {
            return fail("end of URI", p);
        }
        Ok(scheme)
    }

    fn parse_hierarchical(&mut self, start: usize, n: usize) -> Parsed<usize> {
        let mut p = start;
        if self.at(p, n, '/') && self.at(p + 1, n, '/') {
            p += 2;
            let q = self.scan_to(p, n, "/?#");
            if q > p {
                p = self.parse_authority(p, q)?;
            } else if q >= n {
                return fail_expecting("authority", p);
            }
        }
        let q = self.scan_to(p, n, "?#");
        self.check_chars(p, q, L_PATH, H_PATH, "path")?;
        p = q;
        if self.at(p, n, '?') {
            p += 1;
            let q = self.scan_to(p, n, "#");
            self.check_chars(p, q, L_URIC, H_URIC, "query")?;
            p = q;
        }
        Ok(p)
    }

    fn parse_authority(&mut self, p: usize, n: usize) -> Parsed<usize> {
        let server_chars = if self.scan_to(p, n, "]") > p {
            self.scan(p, n, L_SERVER_PERCENT, H_SERVER_PERCENT)? == n
        } else {
            self.scan(p, n, L_SERVER, H_SERVER)? == n
        };
        let qreg = self.scan(p, n, L_REG_NAME, H_REG_NAME)?;
        let reg_chars = qreg == n;
        if reg_chars && !server_chars {
            return Ok(n);
        }
        let mut q = p;
        let mut error = None;
        if server_chars {
            match self.parse_server(p, n, reg_chars) {
                Ok(end) if end < n && reg_chars => q = p,
                Ok(end) if end < n => return fail_expecting("end of authority", end),
                Ok(end) => q = end,
                Err(failure) => error = Some(failure),
            }
        }
        if q < n {
            if reg_chars {
                return Ok(n);
            }
            if let Some(failure) = error {
                return Err(failure);
            }
            return fail("Illegal character in authority", if server_chars { q } else { qreg });
        }
        Ok(n)
    }

    fn parse_server(&mut self, start: usize, n: usize, lenient: bool) -> Parsed<usize> {
        let mut p = start;
        if let Some(q) = self.scan_until(p, n, "/?#", "@").filter(|&q| self.at(q, n, '@')) {
            self.check_chars(p, q, L_USERINFO, H_USERINFO, "user info")?;
            p = q + 1;
        }
        if self.at(p, n, '[') {
            p += 1;
            let q = self.scan_until(p, n, "/?#", "]");
            let Some(q) = q.filter(|&q| q > p && self.at(q, n, ']')) else {
                return Err(UriError { reason: "Expected closing bracket for IPv6 address".to_owned(), index: q });
            };
            let r = self.scan_to(p, q, "%");
            if r > p {
                self.parse_ipv6(p, r)?;
                if r + 1 == q {
                    return Err(UriError { reason: "scope id expected".to_owned(), index: None });
                }
                self.check_chars(r + 1, q, L_SCOPE_ID, H_SCOPE_ID, "scope id")?;
            } else {
                self.parse_ipv6(p, q)?;
            }
            p = q + 1;
        } else {
            let q = self.parse_ipv4(p, n);
            p = match q {
                Some(q) if q > p => q,
                _ => self.parse_hostname(p, n, lenient)?,
            };
        }
        if self.at(p, n, ':') {
            p += 1;
            let q = self.scan_to(p, n, "/");
            if q > p {
                self.check_chars(p, q, L_DIGIT, 0, "port number")?;
                if String::from_utf16_lossy(&self.input[p..q]).parse::<i32>().is_err() {
                    return fail("Malformed port number", p);
                }
                p = q;
            }
        } else if p < n && lenient {
            return Ok(p);
        }
        if p < n {
            return fail_expecting("port number", p);
        }
        Ok(p)
    }

    fn scan_byte(&self, start: usize, n: usize) -> Parsed<usize> {
        let q = self.scan(start, n, L_DIGIT, 0)?;
        if q <= start {
            return Ok(q);
        }
        let mut i = start;
        while self.skip(i, q, '0') > i {
            i += 1;
        }
        let significant = q - i;
        if significant < 3 {
            return Ok(q);
        }
        if significant > 3 || String::from_utf16_lossy(&self.input[start..q]).parse::<i32>().unwrap_or(i32::MAX) > 255 {
            return Ok(start);
        }
        Ok(q)
    }

    fn scan_ipv4(&self, start: usize, n: usize, strict: bool) -> Parsed<Option<usize>> {
        let m = self.scan(start, n, L_DIGIT | L_DOT, 0)?;
        if m <= start || (strict && m != n) {
            return Ok(None);
        }
        let mut p = start;
        let mut q = start;
        for part in 0..7 {
            q = if part % 2 == 0 { self.scan_byte(p, m)? } else { self.skip(p, m, '.') };
            if q <= p {
                break;
            }
            p = q;
            if part == 6 && q >= m {
                return Ok(Some(q));
            }
        }
        if strict {
            return fail("Malformed IPv4 address", q);
        }
        Ok(None)
    }

    fn take_ipv4(&self, start: usize, n: usize, expected: &str) -> Parsed<usize> {
        match self.scan_ipv4(start, n, true)? {
            Some(p) if p > start => Ok(p),
            _ => fail_expecting(expected, start),
        }
    }

    fn parse_ipv4(&self, start: usize, n: usize) -> Option<usize> {
        let p = self.scan_ipv4(start, n, false).ok()??;
        if p > start && p < n && self.input[p] != u16::from(b':') {
            return None;
        }
        Some(p)
    }

    fn parse_hostname(&self, start: usize, n: usize, lenient: bool) -> Parsed<usize> {
        let mut p = start;
        let mut last = None;
        loop {
            let q = self.scan(p, n, L_ALPHANUM, H_ALPHANUM)?;
            if q <= p {
                break;
            }
            last = Some(p);
            p = q;
            let q = self.scan(p, n, L_ALPHANUM | L_DASH, H_ALPHANUM)?;
            if q > p {
                if self.input[q - 1] == u16::from(b'-') {
                    return fail("Illegal character in hostname", q - 1);
                }
                p = q;
            }
            let q = self.skip(p, n, '.');
            if q <= p {
                break;
            }
            p = q;
            if p >= n {
                break;
            }
        }
        if p < n && !self.at(p, n, ':') {
            if lenient {
                return Ok(p);
            }
            return fail("Illegal character in hostname", p);
        }
        let Some(last) = last else {
            return fail_expecting("hostname", start);
        };
        if last > start && !matches(self.input[last], 0, H_ALPHA) {
            return fail("Illegal character in hostname", last);
        }
        Ok(p)
    }

    fn parse_ipv6(&mut self, start: usize, n: usize) -> Parsed<usize> {
        let mut p = start;
        let mut compressed = false;
        match self.scan_hex_sequence(p, n)? {
            Some(q) if q > p => {
                p = q;
                if self.at_str(p, n, "::") {
                    compressed = true;
                    p = self.scan_hex_post(p + 2, n)?;
                } else if self.at(p, n, ':') {
                    p = self.take_ipv4(p + 1, n, "IPv4 address")?;
                    self.ipv6_bytes += 4;
                }
            }
            _ if self.at_str(p, n, "::") => {
                compressed = true;
                p = self.scan_hex_post(p + 2, n)?;
            }
            _ => {}
        }
        if p < n {
            return fail("Malformed IPv6 address", start);
        }
        if self.ipv6_bytes > 16 {
            return fail("IPv6 address too long", start);
        }
        if !compressed && self.ipv6_bytes < 16 {
            return fail("IPv6 address too short", start);
        }
        if compressed && self.ipv6_bytes == 16 {
            return fail("Malformed IPv6 address", start);
        }
        Ok(p)
    }

    fn scan_hex_post(&mut self, start: usize, n: usize) -> Parsed<usize> {
        if start == n {
            return Ok(start);
        }
        match self.scan_hex_sequence(start, n)? {
            Some(q) if q > start => {
                if self.at(q, n, ':') {
                    let p = self.take_ipv4(q + 1, n, "hex digits or IPv4 address")?;
                    self.ipv6_bytes += 4;
                    return Ok(p);
                }
                Ok(q)
            }
            _ => {
                let p = self.take_ipv4(start, n, "hex digits or IPv4 address")?;
                self.ipv6_bytes += 4;
                Ok(p)
            }
        }
    }

    fn scan_hex_sequence(&mut self, start: usize, n: usize) -> Parsed<Option<usize>> {
        let q = self.scan(start, n, L_HEX, H_HEX)?;
        if q <= start || self.at(q, n, '.') {
            return Ok(None);
        }
        if q > start + 4 {
            return fail("IPv6 hexadecimal digit sequence too long", start);
        }
        self.ipv6_bytes += 2;
        let mut p = q;
        while p < n {
            if !self.at(p, n, ':') || self.at(p + 1, n, ':') {
                break;
            }
            p += 1;
            let q = self.scan(p, n, L_HEX, H_HEX)?;
            if q <= p {
                return fail_expecting("digits for an IPv6 address", p);
            }
            if self.at(q, n, '.') {
                p -= 1;
                break;
            }
            if q > p + 4 {
                return fail("IPv6 hexadecimal digit sequence too long", p);
            }
            self.ipv6_bytes += 2;
            p = q;
        }
        Ok(Some(p))
    }
}

const ALLOWED_UNTRUSTED_PROTOCOLS: [&str; 2] = ["http", "https"];

pub fn untrusted_link_error(input: &str) -> Option<String> {
    match scheme(input) {
        Err(error) => Some(error.message(input)),
        Ok(None) => Some(format!("Missing protocol in URI: {input}: {input}")),
        Ok(Some(scheme)) if !ALLOWED_UNTRUSTED_PROTOCOLS.contains(&scheme.to_ascii_lowercase().as_str()) => {
            Some(format!("Unsupported protocol in URI: {input}: {input}"))
        }
        Ok(Some(_)) => None,
    }
}
