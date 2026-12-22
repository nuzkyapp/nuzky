//! How a designed graphic looks: a set built in 3D around who speaks, or a quiet page beside them. The colours of both
//! come from the ground's and one accent, so nothing in a video is out of tune.

use serde::Deserialize;

/// The look of a video whose agent named none.
const DEFAULT: Look = Look::Studio;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    /// A wall of blocks and thick lettering, with who speaks standing before it.
    Studio,
    /// A page with a table drawn in thin lines.
    Clean,
}

impl Default for Look {
    fn default() -> Self {
        DEFAULT
    }
}

impl Look {
    pub fn name(self) -> &'static str {
        match self {
            Look::Studio => "studio",
            Look::Clean => "clean",
        }
    }
}

type Rgb = [f32; 3];

pub fn read(hex: &str) -> Result<Rgb, String> {
    let bad = || format!("bad colour \"{hex}\" (use #RRGGBB)");
    let h = hex.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii()).ok_or_else(bad)?;
    let part = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map(|v| v as f32 / 255.0).map_err(|_| bad());
    Ok([part(0)?, part(2)?, part(4)?])
}

fn write(c: Rgb) -> String {
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] * (1.0 - t) + b[i] * t)
}

/// Relative luminance, as WCAG measures it.
fn light(c: Rgb) -> f32 {
    let [r, g, b] = c.map(|v| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (light(a) + 0.05, light(b) + 0.05);
    if a > b { a / b } else { b / a }
}

const DARK: Rgb = [0.082, 0.071, 0.063];
const PALE: Rgb = [1.0, 0.98, 0.945];

/// The colours of one graphic.
#[derive(Clone, Debug)]
pub struct Palette {
    pub ground: String,
    /// The edge that comes in ahead of a page, and what is behind a set.
    pub edge: String,
    /// Type and lines on the ground.
    pub ink: String,
    pub accent: String,
    /// The thick side of letters.
    pub side: String,
    /// What stands back.
    pub faint: String,
    /// The other accent.
    pub second: String,
    /// The shades of a set, from its light to its floor.
    pub sun: String,
    pub far: String,
    pub near: String,
    pub floor: String,
}

/// `c` with its hue turned by `degrees`, at `saturation` and `value`.
fn turned(c: Rgb, degrees: f32, saturation: f32, value: f32) -> Rgb {
    let hue = (hue(c) + degrees).rem_euclid(360.0) / 60.0;
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + hue).rem_euclid(6.0);
        value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

fn hue(c: Rgb) -> f32 {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = (max - min).max(1e-6);
    let sixth = if max == c[0] {
        (c[1] - c[2]) / d
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    (sixth * 60.0).rem_euclid(360.0)
}

/// The third colour: a hue away from both the ground's and the accent's, and not the olive a dark yellow turns into.
fn third(ground: Rgb, accent: Rgb) -> Rgb {
    let (from, other) = (hue(ground), hue(accent));
    let apart = |a: f32, b: f32| (a - b).rem_euclid(360.0).min((b - a).rem_euclid(360.0));
    let grey = accent.iter().copied().fold(f32::MIN, f32::max) - accent.iter().copied().fold(f32::MAX, f32::min) < 0.12;
    let score = |by: f32| {
        let h = (from + by).rem_euclid(360.0);
        let olive = if (42.0..88.0).contains(&h) { 90.0 } else { 0.0 };
        apart(h, from).min(if grey { 180.0 } else { apart(h, other) * 1.3 }) - olive
    };
    let best =
        [165.0, 195.0, 140.0, 220.0, 115.0, 245.0].into_iter().reduce(|a, b| if score(b) > score(a) { b } else { a });
    turned(ground, best.unwrap_or(165.0), 0.62, 0.8)
}

fn ink_on(ground: Rgb) -> Rgb {
    if contrast(ground, DARK) >= contrast(ground, PALE) { DARK } else { PALE }
}

/// Colours for a video whose agent named none: which of them is the footage's, so videos do not all look alike.
const FALLBACK: [(&str, &str); 8] = [
    ("#E8472B", "#FFD9A8"),
    ("#1F4D3A", "#F4B942"),
    ("#2B2A6B", "#FF7A59"),
    ("#F2B632", "#E8472B"),
    ("#0F6E78", "#FFC94A"),
    ("#7A1F3D", "#FFB3A0"),
    ("#C9D7F2", "#2F4BD8"),
    ("#3A2417", "#FF9142"),
];

pub fn fallback(seed: &str) -> (&'static str, &'static str) {
    let sum = seed.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    FALLBACK[sum as usize % FALLBACK.len()]
}

pub fn palette(color: &str, accent: Option<&str>) -> Result<Palette, String> {
    let ground = read(color)?;
    let ink = ink_on(ground);
    let accent = match accent {
        Some(accent) => read(accent)?,
        None if light(ground) > 0.35 => mix(ground, DARK, 0.7),
        None => mix(ground, [1.0, 0.93, 0.8], 0.8),
    };
    let deeper = if light(ground) > 0.03 { mix(ground, [0.0; 3], 0.5) } else { mix(ground, [1.0; 3], 0.22) };
    Ok(Palette {
        ground: write(ground),
        edge: write(deeper),
        ink: write(ink),
        accent: write(accent),
        side: write(deeper),
        faint: write(mix(ground, ink, 0.28)),
        second: write(third(ground, accent)),
        sun: write(mix(ground, [1.0, 0.97, 0.9], 0.4)),
        far: write(mix(ground, [0.0; 3], 0.2)),
        near: write(mix(ground, [0.0; 3], 0.38)),
        floor: write(mix(ground, [0.0; 3], 0.6)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_reads_on_every_ground() {
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let color = format!("#{r:02X}{g:02X}{b:02X}");
                    let p = palette(&color, None).unwrap();
                    assert!(contrast(read(&p.ground).unwrap(), read(&p.ink).unwrap()) >= 4.1, "{color}");
                }
            }
        }
    }
}
