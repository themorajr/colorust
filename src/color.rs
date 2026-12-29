use crate::{Error, Result};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// The Explorer menu palette, in display order.
pub const PRESETS: [(&str, Rgb); 9] = [
    ("Red", Rgb::new(0xE5, 0x39, 0x35)),
    ("Orange", Rgb::new(0xFB, 0x8C, 0x00)),
    ("Yellow", Rgb::new(0xFD, 0xD8, 0x35)),
    ("Green", Rgb::new(0x43, 0xA0, 0x47)),
    ("Teal", Rgb::new(0x00, 0x89, 0x7B)),
    ("Blue", Rgb::new(0x1E, 0x88, 0xE5)),
    ("Purple", Rgb::new(0x8E, 0x24, 0xAA)),
    ("Pink", Rgb::new(0xD8, 0x1B, 0x60)),
    ("Slate", Rgb::new(0x60, 0x7D, 0x8B)),
];

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Lowercase `rrggbb`, used in file names.
    pub fn slug(self) -> String {
        format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// WCAG relative luminance, 0.0 (black) to 1.0 (white).
    pub fn luminance(self) -> f32 {
        let linear = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Moves HSL lightness by `delta`, keeping hue and saturation.
    pub fn lighten(self, delta: f32) -> Self {
        let (h, s, l) = self.to_hsl();
        Self::from_hsl(h, s, (l + delta).clamp(0.0, 1.0))
    }

    /// Hue in degrees, saturation and lightness in 0..=1.
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let [r, g, b] = [self.r, self.g, self.b].map(|c| f32::from(c) / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d == 0.0 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s, l)
    }

    pub fn from_hsl(h: f32, s: f32, l: f32) -> Self {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let h = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let [r, g, b] = [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8);
        Self { r, g, b }
    }
}

impl FromStr for Rgb {
    type Err = Error;

    /// Accepts `#RRGGBB` or `RRGGBB` in any case.
    fn from_str(s: &str) -> Result<Self> {
        let hex = s.strip_prefix('#').unwrap_or(s);
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::new(format!(
                "invalid color '{s}': expected #RRGGBB, for example #E53935"
            )));
        }
        let n = u32::from_str_radix(hex, 16).map_err(|e| Error::new(e.to_string()))?;
        Ok(Self::new((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_with_or_without_hash_in_any_case() {
        let red = Rgb::new(0xE5, 0x39, 0x35);
        for s in ["#E53935", "E53935", "#e53935", "e53935", "#e53935"] {
            assert_eq!(s.parse::<Rgb>().unwrap(), red);
        }
        assert_eq!(red.to_string(), "#E53935");
        assert_eq!(red.slug(), "e53935");
    }

    #[test]
    fn rejects_malformed_hex() {
        for s in ["", "#", "#FFF", "#GG0000", "##12345", "#1234567", "+12345", "สีแดง", "12 456"]
        {
            assert!(s.parse::<Rgb>().is_err(), "{s:?} should be rejected");
        }
    }

    #[test]
    fn hsl_round_trips() {
        let extremes = [Rgb::new(0, 0, 0), Rgb::new(255, 255, 255), Rgb::new(17, 17, 17)];
        for c in PRESETS.map(|p| p.1).into_iter().chain(extremes) {
            let (h, s, l) = c.to_hsl();
            assert_eq!(Rgb::from_hsl(h, s, l), c);
        }
    }
}
