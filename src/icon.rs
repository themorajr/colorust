//! Procedural icons. Each size is rasterized directly from the same vector
//! description instead of being scaled down, so small sizes stay crisp.

use crate::color::Rgb;
use crate::error::{Context, Result};
use ico::{IconDir, IconDirEntry, IconImage, ResourceType};

const FOLDER_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
const SWATCH_SIZES: [u32; 4] = [16, 20, 24, 32];
/// Samples per pixel along each axis.
const SAMPLES: u32 = 4;

/// Straight (non-premultiplied) color with alpha, all in 0..=1.
type Rgba = [f32; 4];

/// The colored folder, as a complete `.ico` file.
pub fn folder_ico(color: Rgb) -> Result<Vec<u8>> {
    let palette = Palette::new(color);
    encode(&FOLDER_SIZES, |size, x, y| palette.sample(size, x, y))
}

/// A rounded color chip for a menu entry.
pub fn swatch_ico(color: Rgb) -> Result<Vec<u8>> {
    let fill = opaque(color);
    let rim = opaque(rim_color(color));
    encode(&SWATCH_SIZES, |size, x, y| chip(size, x, y, fill, rim))
}

/// A hue wheel chip for the "Custom Color..." entry.
pub fn rainbow_ico() -> Result<Vec<u8>> {
    encode(&SWATCH_SIZES, |size, x, y| {
        let hue = (y - 128.0).atan2(x - 128.0).to_degrees();
        let c = Rgb::from_hsl(hue, 0.85, 0.55);
        chip(size, x, y, opaque(c), opaque(c.lighten(-0.2)))
    })
}

/// `sample` receives the icon size and a point in a 256x256 design space.
fn encode(sizes: &[u32], sample: impl Fn(u32, f32, f32) -> Rgba) -> Result<Vec<u8>> {
    let mut dir = IconDir::new(ResourceType::Icon);
    for &size in sizes {
        let image = IconImage::from_rgba_data(size, size, rasterize(size, &sample));
        let entry = if size == 256 {
            IconDirEntry::encode_as_png(&image)
        } else {
            IconDirEntry::encode_as_bmp(&image)
        };
        dir.add_entry(entry.context(|| "cannot encode icon".into())?);
    }
    let mut bytes = Vec::new();
    dir.write(&mut bytes).context(|| "cannot encode icon".into())?;
    Ok(bytes)
}

fn rasterize(size: u32, sample: &impl Fn(u32, f32, f32) -> Rgba) -> Vec<u8> {
    let step = 256.0 / (size * SAMPLES) as f32;
    let count = (SAMPLES * SAMPLES) as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            // Average premultiplied samples so transparent ones add no color.
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = ((px * SAMPLES + sx) as f32 + 0.5) * step;
                    let y = ((py * SAMPLES + sy) as f32 + 0.5) * step;
                    let [r, g, b, a] = sample(size, x, y);
                    sum = [sum[0] + r * a, sum[1] + g * a, sum[2] + b * a, sum[3] + a];
                }
            }
            let a = sum[3];
            let channel = |v: f32| if a > 0.0 { to_u8(v / a) } else { 0 };
            out.extend([channel(sum[0]), channel(sum[1]), channel(sum[2]), to_u8(a / count)]);
        }
    }
    out
}

/// Every shade of the folder, derived from the requested color.
struct Palette {
    back: Rgba,
    front_top: Rgba,
    front_bottom: Rgba,
    rim: Rgba,
    highlight: f32,
}

impl Palette {
    fn new(color: Rgb) -> Self {
        let (_, _, l) = color.to_hsl();
        // The back panel is normally darker than the flap. Near black there is
        // no darker shade left, so it becomes lighter instead.
        let back = if l < 0.2 { 0.14 } else { -0.13 };
        Self {
            back: opaque(color.lighten(back)),
            front_top: opaque(color.lighten(0.05)),
            front_bottom: opaque(color.lighten(-0.04)),
            rim: opaque(rim_color(color)),
            highlight: if l < 0.2 { 0.22 } else { 0.38 },
        }
    }

    fn sample(&self, size: u32, x: f32, y: f32) -> Rgba {
        // One device pixel in design units: thin details never drop below it.
        let px = 256.0 / size as f32;
        let rim_width = px.max(4.0);

        let front = front_distance(x, y, px);
        let body = back_distance(x, y, px).min(front);

        if body > 0.0 {
            // Soft drop shadow, slightly below the folder.
            let d = back_distance(x, y - 6.0, px).min(front_distance(x, y - 6.0, px));
            let fade = 1.0 - (d / 14.0).clamp(0.0, 1.0);
            return [0.0, 0.0, 0.0, 0.28 * fade * fade];
        }

        let mut c = if front <= 0.0 {
            let t = ((y - FRONT_TOP) / (BOTTOM - FRONT_TOP)).clamp(0.0, 1.0);
            let c = mix(self.front_top, self.front_bottom, t);
            // Bevel: a light line just inside the flap's top edge.
            if y < snap(FRONT_TOP, px) + rim_width { mix(c, [1.0; 4], self.highlight) } else { c }
        } else {
            // The flap casts a short shadow on the back panel.
            let near = 1.0 - (front / 12.0).clamp(0.0, 1.0);
            mix(self.back, [0.0, 0.0, 0.0, 1.0], 0.22 * near)
        };
        if body > -rim_width {
            c = mix(c, self.rim, 0.9);
        }
        c
    }
}

const LEFT: f32 = 16.0;
const RIGHT: f32 = 240.0;
const BOTTOM: f32 = 208.0;
const FRONT_TOP: f32 = 80.0;

/// Moves an edge to the nearest whole device pixel, so it is never blurred.
fn snap(v: f32, px: f32) -> f32 {
    (v / px).round() * px
}

fn front_distance(x: f32, y: f32, px: f32) -> f32 {
    let [left, top, right, bottom] = [LEFT, FRONT_TOP, RIGHT, BOTTOM].map(|v| snap(v, px));
    rounded_rect(x, y, left, top, right, bottom, 16.0)
}

/// The back panel with its tab at the top left.
fn back_distance(x: f32, y: f32, px: f32) -> f32 {
    let [left, top, right, bottom] = [LEFT, 54.0, RIGHT, BOTTOM].map(|v| snap(v, px));
    let tab = rounded_rect(x, y, left, snap(32.0, px), 108.0, 120.0, 14.0);
    let panel = rounded_rect(x, y, left, top, right, bottom, 14.0);
    let union = tab.min(panel);
    if x < 60.0 {
        return union; // The left edges coincide; blending would make a bulge.
    }
    // Smooth union: rounds the inner corner where the tab meets the panel.
    let k = 16.0;
    let h = (k - (tab - panel).abs()).max(0.0) / k;
    union - h * h * k / 4.0
}

fn chip(size: u32, x: f32, y: f32, fill: Rgba, rim: Rgba) -> Rgba {
    let px = 256.0 / size as f32;
    let d = rounded_rect(x, y, 2.0 * px, 2.0 * px, 256.0 - 2.0 * px, 256.0 - 2.0 * px, 48.0);
    if d > 0.0 {
        [0.0; 4]
    } else if d > -px {
        rim
    } else {
        fill
    }
}

/// An outline that contrasts with `color`: light folders get a dark edge so
/// they show on a light background, dark folders get a light edge.
fn rim_color(color: Rgb) -> Rgb {
    let y = color.luminance();
    if y < 0.05 {
        color.lighten(0.45)
    } else if y > 0.75 {
        color.lighten(-0.42)
    } else {
        color.lighten(-0.16)
    }
}

/// Signed distance to a rounded rectangle; negative inside.
fn rounded_rect(x: f32, y: f32, left: f32, top: f32, right: f32, bottom: f32, r: f32) -> f32 {
    let qx = (x - (left + right) / 2.0).abs() - (right - left) / 2.0 + r;
    let qy = (y - (top + bottom) / 2.0).abs() - (bottom - top) / 2.0 + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn opaque(c: Rgb) -> Rgba {
    [f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, 1.0]
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn to_u8(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PRESETS;

    fn decode(bytes: &[u8]) -> Vec<(IconImage, bool)> {
        let dir = IconDir::read(std::io::Cursor::new(bytes)).unwrap();
        dir.entries().iter().map(|e| (e.decode().unwrap(), e.is_png())).collect()
    }

    fn pixel(image: &IconImage, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width() + x) * 4) as usize;
        image.rgba_data()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn folder_has_every_size_and_only_256_is_png() {
        let images = decode(&folder_ico(PRESETS[0].1).unwrap());
        let sizes: Vec<_> = images.iter().map(|(i, png)| (i.width(), *png)).collect();
        assert_eq!(
            sizes,
            [(16, false), (24, false), (32, false), (48, false), (64, false), (256, true)]
        );
    }

    #[test]
    fn flap_stays_close_to_the_requested_color() {
        for (name, color) in PRESETS {
            let images = decode(&folder_ico(color).unwrap());
            let [r, g, b, a] = pixel(&images[5].0, 128, 150);
            assert_eq!(a, 255);
            for (got, want) in [(r, color.r), (g, color.g), (b, color.b)] {
                assert!(got.abs_diff(want) <= 16, "{name}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn extreme_colors_contrast_with_matching_backgrounds() {
        // Explorer's dark background is about #191919 and the light one #FFFFFF.
        for (color, background) in [("111111", "191919"), ("FFFFFF", "FFFFFF")] {
            let images = decode(&folder_ico(color.parse().unwrap()).unwrap());
            for (image, _) in &images {
                let mid = image.width() / 2;
                // Walk in from the left edge to the first opaque pixel: the rim.
                let x = (0..mid).find(|&x| pixel(image, x, mid)[3] == 255).unwrap();
                let [r, g, b, _] = pixel(image, x, mid);
                let rim = Rgb::new(r, g, b).luminance() + 0.05;
                let bg = background.parse::<Rgb>().unwrap().luminance() + 0.05;
                let ratio = rim.max(bg) / rim.min(bg);
                assert!(ratio >= 2.0, "#{color} at {}: {ratio}", image.width());
            }
        }
    }

    #[test]
    fn corners_are_transparent() {
        for (image, _) in decode(&folder_ico(PRESETS[5].1).unwrap()) {
            assert_eq!(pixel(&image, 0, 0)[3], 0);
        }
        for bytes in [swatch_ico(PRESETS[5].1).unwrap(), rainbow_ico().unwrap()] {
            for (image, _) in decode(&bytes) {
                assert_eq!(pixel(&image, 0, 0)[3], 0);
                assert_eq!(pixel(&image, image.width() / 2, image.width() / 2)[3], 255);
            }
        }
    }
}
