use super::{COLORS, LIMIT, Message, Style, TagGroup, color_name};

type Rgb = [u8; 3];
const PALETTE: [u32;16] = [
    0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xffaa00, 0xaaaaaa,
    0x555555, 0x5555ff, 0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
];

pub(crate) fn rgb(color: &str) -> Option<u32> {
    let color = color_name(color)?;
    if let Some(hex) = color.strip_prefix('#') { u32::from_str_radix(hex, 16).ok() }
    else { Some(PALETTE[COLORS.iter().position(|name| *name == color)?]) }
}

fn interpolate(from: Rgb, to: Rgb, mix: f64) -> Rgb {
    std::array::from_fn(|i| (f64::from(from[i]) + (f64::from(to[i])-f64::from(from[i]))*mix).round() as u8)
}

pub(super) struct Gradient {
    palette: Vec<Rgb>,
    phase: f64,
    rainbow: bool,
    transition: bool,
    count: usize,
    cursor: usize,
}

impl Gradient {
    pub(super) fn parse(name: &str, args: &[String], groups: i32) -> Option<Self> {
        let group = match name {
            "gradient" => TagGroup::Gradient,
            "rainbow" => TagGroup::Rainbow,
            "transition" => TagGroup::Transition,
            _ => return None,
        };
        if groups & group as i32 == 0 { return None; }
        let mut palette;
        let mut phase = 0.0;
        if name == "rainbow" {
            if args.len() > 1 { return None; }
            palette = vec![[255,0,0],[255,255,0],[0,255,0],[0,255,255],[0,0,255],[255,0,255],[255,0,0]];
            if let Some(arg) = args.first() {
                let number = if let Some(value) = arg.strip_prefix('!') { palette.reverse(); value } else { arg };
                if !number.is_empty() { phase = f64::from(number.parse::<i32>().ok()?); }
            }
        } else {
            let mut args = args;
            if let Some(number) = args.last().and_then(|arg| arg.parse::<f64>().ok()) {
                if !(-1.0..=1.0).contains(&number) { return None; }
                phase = number;
                args = &args[..args.len()-1];
            }
            palette = Vec::new();
            for color in args {
                let [_,r,g,b] = rgb(&color.to_ascii_lowercase())?.to_be_bytes();
                palette.push([r,g,b]);
            }
            if palette.is_empty() { palette = vec![[255;3],[0;3]]; }
            if phase < 0.0 {
                palette.reverse();
                phase += 1.0;
            }
        }
        Some(Self { palette, phase, rainbow: name=="rainbow", transition: name=="transition", count:0, cursor:0 })
    }

    fn next(&mut self) -> String {
        let len = self.palette.len() - 1;
        let cursor = self.cursor;
        self.cursor += 1;
        let position = if self.rainbow {
            ((cursor as f64 + self.phase) / self.count.max(1) as f64).rem_euclid(1.0)
        } else if self.transition {
            self.phase
        } else {
            let step = cursor as f64 / self.count.saturating_sub(1).max(1) as f64 + self.phase;
            if step > 1.0 { 2.0 - step } else { step }
        } * len as f64;
        let index = (position as usize).min(len);
        let [r,g,b] = interpolate(self.palette[index], self.palette[(index+1).min(len)], position.fract());
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

impl Message {
    pub(super) fn apply_gradients(self, mut gradients: Vec<Gradient>) -> Result<Self, String> {
        if gradients.is_empty() { return Ok(self); }
        let mut result = Message::default();
        for (text,style) in self.parts() {
            if let Some(index) = style.gradient {
                let gradient = &mut gradients[index];
                gradient.count += if style.content.is_some() || gradient.transition { 1 } else { text.chars().count() };
            }
        }
        for (text,style) in self.parts() {
            let Some(index) = style.gradient else { result.push(text,style); continue };
            let mut style = Style { gradient: None, ..style.clone() };
            let gradient = &mut gradients[index];
            if style.content.is_some() || gradient.transition {
                style.color = Some(gradient.next());
                result.push(text,&style);
            } else {
                for ch in text.chars() {
                    if result.size() >= LIMIT { return Err("gradient exceeds component limit".into()); }
                    style.color = Some(gradient.next());
                    result.push(ch.encode_utf8(&mut [0;4]), &style);
                }
            }
        }
        if self.text() != result.text() { return Err("gradient exceeds component limit".into()); }
        Ok(result)
    }
}
