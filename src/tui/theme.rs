//! Colors are roles. A theme gives each role a shade when the screen is drawn, so changing it never lays text out again.
use super::text::{Color, Shade, Span, Style};

#[derive(Debug, PartialEq)]
pub struct Shades { text: u32, muted: u32, /** In the order of `Color`: red, green, yellow, accent, magenta, cyan. */ ink: [u32; 6], /** Selected, added, removed. */ tint: [u32; 3] }

#[derive(Debug, PartialEq)]
pub struct Theme { pub name: &'static str, pub help: &'static str, /** None uses the terminal's own colors. */ shades: Option<Shades>, color: bool }

pub const THEMES: [Theme; 11] = [
    Theme { name: "auto", help: "Follows your terminal's background", shades: None, color: true },
    Theme { name: "sunset", help: "Warm evening shades. What auto uses on dark backgrounds", shades: Some(Shades { text: 0xF3E6DC, muted: 0x9C8577, ink: [0xF2727F, 0xB5CE7A, 0xF6C177, 0xFF9E64, 0xE39BC9, 0x8CCFC1], tint: [0x3A2A24, 0x2A331E, 0x42211F] }), color: true },
    Theme { name: "dark", help: "For dark backgrounds", shades: Some(Shades { text: 0xE6EAF0, muted: 0x828B99, ink: [0xF58080, 0x7FD796, 0xF0C674, 0x7DB0FF, 0xC9A2F7, 0x74D2DD], tint: [0x222C3D, 0x14301F, 0x3B1D21] }), color: true },
    Theme { name: "light", help: "For light backgrounds", shades: Some(Shades { text: 0x1B1F24, muted: 0x6A737D, ink: [0xC62F3A, 0x1A7A36, 0x8F6100, 0x1F66D6, 0x7C4BD1, 0x0B6E80], tint: [0xE2ECFC, 0xDCF5E3, 0xFCE5E6] }), color: true },
    Theme { name: "midnight", help: "Deep blue and violet", shades: Some(Shades { text: 0xD5DAF0, muted: 0x737AA2, ink: [0xF7768E, 0x9ECE6A, 0xE0AF68, 0x8AA6FF, 0xBB9AF7, 0x7DCFFF], tint: [0x272C47, 0x1E3326, 0x3E2130] }), color: true },
    Theme { name: "forest", help: "Soft greens", shades: Some(Shades { text: 0xDDE7DC, muted: 0x7F9183, ink: [0xE88080, 0xA3D977, 0xE3C878, 0x7FC8A9, 0xC8A7DE, 0x83CFD6], tint: [0x20332B, 0x1B3620, 0x3C2222] }), color: true },
    Theme { name: "rose", help: "Soft pink, for light backgrounds", shades: Some(Shades { text: 0x3B2A33, muted: 0x8A7480, ink: [0xB83245, 0x3B7D4F, 0x946200, 0xC2417C, 0x8250B8, 0x20707F], tint: [0xF9E3EC, 0xE0F2E4, 0xFBE0E2] }), color: true },
    Theme { name: "dark-daltonized", help: "Dark, with blue and orange instead of green and red", shades: Some(Shades { text: 0xE6EAF0, muted: 0x828B99, ink: [0xF0A050, 0x6CB6F5, 0xEAD46A, 0x8CB4FF, 0xCFA8F2, 0x7FD0DC], tint: [0x222C3D, 0x142C45, 0x402B14] }), color: true },
    Theme { name: "light-daltonized", help: "Light, with blue and orange instead of green and red", shades: Some(Shades { text: 0x1B1F24, muted: 0x6A737D, ink: [0xA85200, 0x0B62B0, 0x7D6600, 0x1F5FC4, 0x7C4BD1, 0x0B6E80], tint: [0xE2ECFC, 0xDCEBFA, 0xFBE8D3] }), color: true },
    Theme { name: "terminal", help: "Your terminal's own colors", shades: None, color: true },
    Theme { name: "mono", help: "No colors", shades: None, color: false },
];

impl Theme {
    pub fn named(name: &str, is_dark: Option<bool>) -> &'static Theme {
        let find = |name: &str| THEMES.iter().find(|t| t.name == name);
        match find(name) { Some(theme) if theme.name != "auto" => theme, _ => find(if is_dark == Some(false) { "light" } else { "sunset" }).unwrap_or(&THEMES[0]) }
    }
}

/// How many colors the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Depth { None, Basic, Indexed, Full }

impl Depth {
    pub fn detect(get: impl Fn(&str) -> Option<String>) -> Depth {
        if get("NO_COLOR").is_some_and(|v| !v.is_empty()) { return Depth::None; }
        let term = get("TERM").unwrap_or_default();
        if term == "dumb" { return Depth::None; }
        if crate::platform::terminal::FULL_COLOR || get("COLORTERM").is_some_and(|v| v.contains("truecolor") || v.contains("24bit")) { return Depth::Full; }
        if ["256color", "kitty", "ghostty"].iter().any(|t| term.contains(t)) { Depth::Indexed } else { Depth::Basic }
    }
    pub fn name(self) -> &'static str { match self { Depth::None => "no colors", Depth::Basic => "16 colors", Depth::Indexed => "256 colors", Depth::Full => "full color" } }
}

#[derive(Debug, PartialEq)]
pub struct Accent { pub name: &'static str, dark: u32, light: u32, basic: u8 }

pub const ACCENTS: [Accent; 8] = [
    Accent { name: "red", dark: 0xF58080, light: 0xC62F3A, basic: 31 },
    Accent { name: "orange", dark: 0xFFA566, light: 0xB35309, basic: 33 },
    Accent { name: "yellow", dark: 0xF0C674, light: 0x8F6100, basic: 33 },
    Accent { name: "green", dark: 0x7FD796, light: 0x1A7A36, basic: 32 },
    Accent { name: "cyan", dark: 0x74D2DD, light: 0x0B6E80, basic: 36 },
    Accent { name: "blue", dark: 0x7DB0FF, light: 0x1F66D6, basic: 34 },
    Accent { name: "purple", dark: 0xC9A2F7, light: 0x7C4BD1, basic: 35 },
    Accent { name: "pink", dark: 0xF79AC8, light: 0xBF3B82, basic: 35 },
];

/// Turns a style into the terminal's codes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint { pub theme: &'static Theme, pub accent: Option<&'static Accent>, pub depth: Depth }

fn parts(shade: u32) -> [i64; 3] { [shade >> 16 & 0xFF, shade >> 8 & 0xFF, shade & 0xFF].map(i64::from) }

/// The closest entry in the 256-color cube or gray ramp.
fn indexed(shade: u32) -> i64 {
    const STEPS: [i64; 6] = [0, 95, 135, 175, 215, 255];
    let color = parts(shade);
    let cube = color.map(|v| (0..6).min_by_key(|s| (STEPS[*s] - v).abs()).unwrap_or(0));
    let gray = ((color.iter().sum::<i64>() / 3 - 3) / 10).clamp(0, 23);
    let far = |c: [i64; 3]| (0..3).map(|n| (c[n] - color[n]).pow(2)).sum::<i64>();
    if far(cube.map(|s| STEPS[s])) <= far([8 + gray * 10; 3]) { 16 + 36 * cube[0] as i64 + 6 * cube[1] as i64 + cube[2] as i64 } else { 232 + gray }
}

impl Paint {
    pub const PLAIN: Paint = Paint { theme: &THEMES[0], accent: None, depth: Depth::None };

    fn shade(&self, shade: u32, lead: u8) -> String {
        if self.depth == Depth::Full { let [r, g, b] = parts(shade); format!("{lead};2;{r};{g};{b}") } else { format!("{lead};5;{}", indexed(shade)) }
    }

    fn codes(&self, style: Style) -> String {
        let color = self.depth != Depth::None && self.theme.color;
        let shades = self.theme.shades.as_ref().filter(|_| color && self.depth >= Depth::Indexed);
        let mut codes: Vec<String> = [(style.bold, "1"), (style.italic, "3"), (style.underline, "4")].iter().filter(|c| c.0 && self.depth != Depth::None).map(|c| c.1.into()).collect();
        if style.dim && self.depth != Depth::None { codes.push(match shades { Some(s) if style.color.is_none() => self.shade(s.muted, 38), _ => "2".into() }); }
        if color && let Some(ink) = style.color {
            codes.push(match (self.accent.filter(|_| ink == Color::Accent), shades) {
                (Some(accent), _) if self.depth >= Depth::Indexed => self.shade(if self.theme.shades.as_ref().is_some_and(|s| s.text >> 16 < 128) { accent.light } else { accent.dark }, 38),
                (Some(accent), _) => accent.basic.to_string(),
                (None, Some(shades)) => self.shade(shades.ink[ink as usize - 31], 38),
                (None, None) => (ink as u8).to_string(),
            });
        }
        if let (Some(tint), Some(shades)) = (style.tint, shades) {
            codes.push(self.shade(shades.tint[tint as usize], 48));
            if style.color.is_none() && !style.dim { codes.push(self.shade(shades.text, 38)); }
        }
        if let Some(raw) = style.raw && self.depth != Depth::None {
            if raw.inverse { codes.push("7".into()); }
            for (shade, lead) in [(raw.front, 30u8), (raw.back, 40)] {
                match shade {
                    Some(Shade::Indexed(n)) if n < 8 => codes.push((lead + n).to_string()),
                    Some(Shade::Indexed(n)) if n < 16 => codes.push((lead + 52 + n).to_string()),
                    Some(Shade::Indexed(n)) if self.depth >= Depth::Indexed => codes.push(format!("{};5;{n}", lead + 8)),
                    Some(Shade::Full(r, g, b)) if self.depth >= Depth::Indexed => codes.push(self.shade(u32::from_be_bytes([0, r, g, b]), lead + 8)),
                    _ => {}
                }
            }
        }
        if codes.is_empty() { String::new() } else { format!("\x1b[{}m", codes.join(";")) }
    }

    /// Links are printed only for web addresses that cannot end the sequence early.
    pub fn text(&self, span: &Span) -> String {
        let codes = self.codes(span.style);
        let body = if codes.is_empty() { span.text.clone() } else { format!("{codes}{}\x1b[0m", span.text) };
        match &span.link {
            Some(link) if self.depth != Depth::None && (link.starts_with("https://") || link.starts_with("http://")) && link.bytes().all(|b| b > 0x20 && b < 0x7F) => format!("\x1b]8;;{link}\x1b\\{body}\x1b]8;;\x1b\\"),
            _ => body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::text::{span, ACCENT, PLAIN};

    #[test]
    fn the_default_on_a_dark_terminal_is_the_orange_one() {
        let paint = Paint { theme: Theme::named("auto", Some(true)), accent: None, depth: Depth::Full };
        assert_eq!(paint.text(&span("x", ACCENT)), "\x1b[38;2;255;158;100mx\x1b[0m");
        assert_eq!(Theme::named("auto", Some(false)).name, "light");
        assert_eq!(Paint::PLAIN.text(&span("x", ACCENT)), "x");
    }

    #[test]
    fn a_link_cannot_carry_codes() {
        let mut s = span("x", PLAIN);
        s.link = Some("https://a\x1b]0;b".into());
        assert_eq!(Paint { depth: Depth::Full, ..Paint::PLAIN }.text(&s), "x");
    }
}
