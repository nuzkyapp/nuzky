//! The looks a designed graphic comes in. A look decides what a graphic stands on, how it is lettered and printed and
//! how it moves; what it says and in which colours is the video's own. Another look is another arm of `Look::style`.

use serde::Deserialize;

/// How long a graphic takes to leave, in seconds.
pub const LEAVE_S: f64 = 0.6;

/// What a graphic gets when neither the agent nor the video's other graphics say otherwise.
const DEFAULT: Look = Look::Studio;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    /// A field of colour to the edge of the picture, thick printed pictures and heavy condensed type.
    Poster,
    /// A built set in three dimensions around who speaks: a wall, solid things and letters, a lamp.
    Studio,
    /// Lettering and pictures straight in the shot, large, beside who speaks.
    Shot,
    /// A quiet field, thin rules and plain type, for a company or a calm voice.
    Clean,
    /// A sheet of paper laid on the picture, set in a serif as a printed page.
    Paper,
}

impl Default for Look {
    fn default() -> Self {
        DEFAULT
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// To the edges of the picture on its side; the video moves over.
    Field,
    /// None: it stands in the shot.
    Shot,
    /// A sheet of paper lying on a field.
    Sheet,
}

/// One cut of type: its family, weight, tracking and line height.
#[derive(Clone, Copy, Debug)]
pub struct Type {
    /// How wide a digit is, in its size.
    pub digit: f32,
    pub family: &'static str,
    pub weight: u16,
    pub tracking: f32,
    pub leading: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub ground: Ground,
    /// Large words and numbers.
    pub display: Type,
    /// Titles, labels and notes.
    pub text: Type,
    /// What the ground is printed with.
    pub grain: bool,
    /// Whether pictures are printed in dots.
    pub dots: bool,
    /// How thick pictures and numbers are, as a share of their size.
    pub block: f32,
    /// Whether pictures sway a little while they show.
    pub alive: bool,
    /// How large pictures are for what the others show them at.
    pub pictures: f32,
    /// Whether its things stand in a place of hills and sky.
    pub world: bool,
}

const fn cut(family: &'static str, digit: f32, weight: u16, tracking: f32, leading: f32) -> Type {
    Type { digit, family, weight, tracking, leading }
}

impl Look {
    pub fn name(self) -> &'static str {
        match self {
            Look::Poster => "poster",
            Look::Studio => "studio",
            Look::Shot => "shot",
            Look::Clean => "clean",
            Look::Paper => "paper",
        }
    }

    pub fn style(self) -> Style {
        match self {
            Look::Poster | Look::Studio => Style {
                ground: Ground::Field,
                display: cut("Archivo Condensed", 0.47, 850, -0.015, 0.96),
                text: cut("Archivo", 0.6, 700, -0.01, 1.1),
                grain: true,
                dots: true,
                block: 0.055,
                alive: true,
                pictures: 1.0,
                world: true,
            },
            Look::Shot => Style {
                ground: Ground::Shot,
                display: cut("Archivo Expanded", 0.76, 850, -0.03, 0.98),
                text: cut("Archivo", 0.6, 650, -0.005, 1.12),
                grain: false,
                dots: true,
                block: 0.045,
                alive: true,
                pictures: 0.9,
                world: false,
            },
            Look::Clean => Style {
                ground: Ground::Field,
                display: cut("Archivo", 0.6, 600, -0.03, 1.02),
                text: cut("Archivo", 0.6, 500, -0.005, 1.18),
                grain: false,
                dots: false,
                block: 0.0,
                alive: false,
                pictures: 0.62,
                world: false,
            },
            Look::Paper => Style {
                ground: Ground::Sheet,
                display: cut("Newsreader Display", 0.55, 600, -0.025, 1.0),
                text: cut("Archivo", 0.6, 600, 0.0, 1.16),
                grain: true,
                dots: true,
                block: 0.0,
                alive: false,
                pictures: 0.9,
                world: false,
            },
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

/// The colours of one graphic, all from the ground's and one accent, so nothing in a video is out of tune.
#[derive(Clone, Debug)]
pub struct Palette {
    pub ground: String,
    /// What a sheet lies on.
    pub field: String,
    /// The edge that comes in ahead of the ground.
    pub edge: String,
    /// Type and lines on the ground.
    pub ink: String,
    /// What pictures are filled with, and what is marked.
    pub accent: String,
    /// The thick side of pictures and numbers.
    pub side: String,
    /// Pictures and bars that stand back.
    pub faint: String,
    /// Whether type reads on the accent, so a mark goes behind the words and not under them.
    pub marks_behind: bool,
    /// Whether type needs a soft shadow to stand out from the footage.
    pub shadow: bool,
    /// What the lesser pictures of a scene are filled with.
    pub ground_light: String,
    /// The other accent, for what acts on a picture.
    pub second: String,
    /// Type on the accent.
    pub accent_ink: String,
    /// The layers of a place, from the sky's print to the floor, and type on the floor.
    pub shade: String,
    pub sun: String,
    pub far: String,
    pub near: String,
    pub floor: String,
    pub floor_ink: String,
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

pub fn palette(style: &Style, color: &str, accent: Option<&str>) -> Result<Palette, String> {
    let color = read(color)?;
    let ground = match style.ground {
        Ground::Sheet => PALE,
        Ground::Field | Ground::Shot => color,
    };
    if style.ground == Ground::Shot {
        // The colour is the lettering's own, as nothing is behind it; its thick side stands out from it either way.
        let pale = light(color) > 0.18;
        let side = if pale { DARK } else { PALE };
        let fill = accent.map(read).transpose()?.unwrap_or(mix(color, side, if pale { 0.62 } else { 0.8 }));
        return Ok(Palette {
            ground: write(color),
            field: write(color),
            edge: write(side),
            ink: write(color),
            accent: write(fill),
            side: write(side),
            faint: write(mix(color, side, 0.5)),
            marks_behind: contrast(color, fill) >= 3.0,
            shadow: pale,
            ground_light: write(mix(fill, side, 0.4)),
            second: write(third(color, fill)),
            accent_ink: write(ink_on(fill)),
            shade: write(mix(color, [0.0; 3], 0.13)),
            sun: write(mix(color, [1.0, 0.97, 0.9], 0.4)),
            far: write(mix(color, [0.0; 3], 0.2)),
            near: write(mix(color, [0.0; 3], 0.38)),
            floor: write(mix(color, [0.0; 3], 0.6)),
            floor_ink: write(ink_on(mix(color, [0.0; 3], 0.6))),
        });
    }
    let ink = if contrast(ground, DARK) >= contrast(ground, PALE) { DARK } else { PALE };
    let accent = match (accent, style.ground) {
        (Some(accent), _) => read(accent)?,
        (None, Ground::Sheet) => color,
        (None, _) if light(ground) > 0.35 => [1.0; 3],
        (None, _) => mix(ground, [1.0, 0.93, 0.8], 0.8),
    };
    let deeper = if light(ground) > 0.03 { mix(ground, [0.0; 3], 0.5) } else { mix(ground, [1.0; 3], 0.22) };
    Ok(Palette {
        ground: write(ground),
        field: write(color),
        edge: write(if style.ground == Ground::Sheet { mix(color, [0.0; 3], 0.5) } else { deeper }),
        ink: write(ink),
        accent: write(accent),
        side: write(deeper),
        faint: write(mix(ground, ink, 0.28)),
        // A quiet page is underlined, not marked over.
        marks_behind: style.grain && contrast(ink, accent) >= 3.0,
        shadow: false,
        ground_light: write(if light(ground) > 0.35 { mix(ground, [1.0; 3], 0.55) } else { mix(ground, PALE, 0.42) }),
        second: write(third(if style.ground == Ground::Sheet { color } else { ground }, accent)),
        accent_ink: write(ink_on(accent)),
        shade: write(mix(ground, [0.0; 3], 0.13)),
        sun: write(mix(ground, [1.0, 0.97, 0.9], 0.4)),
        far: write(mix(ground, [0.0; 3], 0.2)),
        near: write(mix(ground, [0.0; 3], 0.38)),
        floor: write(mix(ground, [0.0; 3], 0.6)),
        floor_ink: write(ink_on(mix(ground, [0.0; 3], 0.6))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_reads_on_every_ground() {
        let style = Look::Poster.style();
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let color = format!("#{r:02X}{g:02X}{b:02X}");
                    let p = palette(&style, &color, None).unwrap();
                    assert!(contrast(read(&p.ground).unwrap(), read(&p.ink).unwrap()) >= 4.1, "{color}");
                }
            }
        }
    }
}
