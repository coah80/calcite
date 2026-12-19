use serde_json::Value as Json;

struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn take(&mut self, c: char) -> bool {
        if let Some(rest) = self.0.strip_prefix(c) {
            self.0 = rest;
            true
        } else {
            false
        }
    }

    fn skip(&mut self) {
        loop {
            self.0 = self.0.trim_start();
            if !self.0.starts_with('#') && !self.0.starts_with("//") {
                break;
            }
            self.0 = self.0.split_once('\n').map_or("", |p| p.1);
        }
    }

    fn quoted(&mut self) -> Result<String, String> {
        let mut tokens = serde_json::Deserializer::from_str(self.0).into_iter::<String>();
        let value = tokens
            .next()
            .ok_or("missing string")?
            .map_err(|e| e.to_string())?;
        self.0 = &self.0[tokens.byte_offset()..];
        Ok(value)
    }

    fn bare(&mut self, key: bool) -> Result<String, String> {
        let end = self
            .0
            .char_indices()
            .find(|&(i, c)| {
                matches!(
                    c,
                    '\n' | '\r' | '{' | '}' | '[' | ']' | ',' | '#' | '=' | ':'
                ) || key && c == '.'
                    || self.0[i..].starts_with("//")
            })
            .map_or(self.0.len(), |p| p.0);
        let token = self.0[..end].trim();
        if token.is_empty() {
            return Err("expected key or value".into());
        }
        self.0 = &self.0[end..];
        Ok(token.to_owned())
    }

    fn value(&mut self, depth: u8) -> Result<Json, String> {
        if depth == 0 {
            return Err("configuration too deep".into());
        }
        self.skip();
        if self.take('{') {
            return self.object(depth - 1, true);
        }
        if self.take('[') {
            let mut items = Vec::new();
            loop {
                self.skip();
                if self.take(']') {
                    return Ok(Json::Array(items));
                }
                items.push(self.value(depth - 1)?);
                self.skip();
                self.take(',');
            }
        }
        if self.0.starts_with('"') {
            return self.quoted().map(Json::String);
        }
        let token = self.bare(false)?;
        Ok(serde_json::from_str(&token).unwrap_or(Json::String(token)))
    }

    fn key(&mut self) -> Result<String, String> {
        self.skip();
        let key = if self.0.starts_with('"') { self.quoted()? } else { self.bare(true)? };
        self.skip();
        Ok(key)
    }

    fn object(&mut self, depth: u8, braced: bool) -> Result<Json, String> {
        let mut root = serde_json::json!({});
        let mut section = Vec::<String>::new();
        loop {
            self.skip();
            if (braced && self.take('}')) || (!braced && self.0.is_empty()) {
                return Ok(root);
            }
            let mut parent = &mut root;
            if !braced && self.take('[') {
                section.clear();
                loop {
                    if section.len() >= depth as usize { return Err("configuration too deep".into()); }
                    let name = self.key()?;
                    parent = &mut parent[&name];
                    if parent.is_null() { *parent = serde_json::json!({}); }
                    if !parent.is_object() { return Err("table conflicts with value".into()); }
                    section.push(name);
                    if self.take(']') { break; }
                    if !self.take('.') { return Err("unterminated table".into()); }
                }
                continue;
            }
            for name in &section { parent = &mut parent[name]; }
            let mut count = section.len() as u8;
            loop {
                if count >= depth {
                    return Err("configuration too deep".into());
                }
                count += 1;
                let name = self.key()?;
                if !parent.is_object() {
                    *parent = serde_json::json!({});
                }
                parent = &mut parent[name];
                if !self.take('.') {
                    break;
                }
            }
            if !self.take('=') && !self.take(':') && !self.0.starts_with('{') {
                return Err("expected =, : or {".into());
            }
            *parent = self.value(depth - count + 1)?;
            self.skip();
            self.take(',');
        }
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Json, String> {
    let mut parser = Parser(
        std::str::from_utf8(bytes)
            .map_err(|e| e.to_string())?
            .trim_start_matches('\u{feff}'),
    );
    parser.skip();
    let braced = parser.take('{');
    let data = parser.object(64, braced)?;
    parser.skip();
    if !parser.0.is_empty() {
        return Err("trailing configuration data".into());
    }
    Ok(data)
}
