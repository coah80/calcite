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

fn pride_flag(name: &str) -> Option<&'static [u32]> {
    Some(match name {
        "pride" => &[0xe50000,0xff8d00,0xffee00,0x028121,0x004cff,0x770088],
        "progress" => &[0xffffff,0xffafc7,0x73d7ee,0x613915,0x000000,0xe50000,0xff8d00,0xffee00,0x028121,0x004cff,0x770088],
        "trans" => &[0x5bcffb,0xf5abb9,0xffffff,0xf5abb9,0x5bcffb],
        "bi" => &[0xd60270,0x9b4f96,0x0038a8],
        "pan" => &[0xff1c8d,0xffd700,0x1ab3ff],
        "nb" => &[0xfcf431,0xfcfcfc,0x9d59d2,0x282828],
        "lesbian" => &[0xd62800,0xff9b56,0xffffff,0xd462a6,0xa40062],
        "ace" => &[0x000000,0xa4a4a4,0xffffff,0x810081],
        "agender" => &[0x000000,0xbababa,0xffffff,0xbaf484,0xffffff,0xbababa,0x000000],
        "demisexual" => &[0x000000,0xffffff,0x6e0071,0xd3d3d3],
        "genderqueer" => &[0xb57fdd,0xffffff,0x49821e],
        "genderfluid" => &[0xfe76a2,0xffffff,0xbf12d7,0x000000,0x303cbe],
        "intersex" => &[0xffd800,0x7902aa,0xffd800],
        "aro" => &[0x3ba740,0xa8d47a,0xffffff,0xababab,0x000000],
        "baker" => &[0xcd66ff,0xff6599,0xfe0000,0xfe9900,0xffff01,0x009900,0x0099cb,0x350099,0x990099],
        "philly" => &[0x000000,0x784f17,0xfe0000,0xfd8c00,0xffe500,0x119f0b,0x0644b3,0xc22edc],
        "queer" => &[0x000000,0x9ad9ea,0x00a3e8,0xb5e51d,0xffffff,0xffc90d,0xfc6667,0xfeaec9,0x000000],
        "gay" => &[0x078e70,0x26ceaa,0x98e8c1,0xffffff,0x7bade2,0x5049cb,0x3d1a78],
        "bigender" => &[0xc479a0,0xeca6cb,0xd5c7e8,0xffffff,0xd5c7e8,0x9ac7e8,0x6c83cf],
        "demigender" => &[0x7f7f7f,0xc3c3c3,0xfbff74,0xffffff,0xfbff74,0xc3c3c3,0x7f7f7f],
        _ => return None,
    })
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
            "pride" => TagGroup::Pride,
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
        } else if name == "pride" {
            if args.len() > 2 { return None; }
            let named = args.first().and_then(|flag| pride_flag(&flag.to_ascii_lowercase()));
            let colors = match named { Some(colors) => colors, None if args.len() < 2 => pride_flag("pride")?, None => return None };
            palette = colors.iter().map(|color| {
                let [_,r,g,b] = color.to_be_bytes();
                [r,g,b]
            }).collect();
            if let Some(number) = args.get(usize::from(named.is_some())) {
                phase = number.parse::<f64>().ok().filter(|n| (-1.0..=1.0).contains(n))?;
                if phase < 0.0 { palette.reverse(); phase += 1.0; }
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
