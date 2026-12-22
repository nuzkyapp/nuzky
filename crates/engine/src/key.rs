//! Chroma key: takes a green or blue screen out of a clip's picture (`model::ChromaKey`), and finds the screen's
//! colour in the footage.
//!
//! The GPU draws the key into a texture of the frame's own size before the clip's effects, colour and mask, so all
//! of them work on the cut-out picture, in the preview and in export alike. It looks at colour apart from brightness:
//! the colour difference of a pixel, split into how far it goes towards the screen's own hue and how far beside it.
//! In a pixel where a strand of hair covers part of the screen, the share along the screen's hue is the share of
//! screen in it, so the same number says how see-through the pixel is and how much of the screen's colour to take out.

use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::effects::source_time;
use crate::gpu::hdr_to_sdr;
use crate::media::{Transfer, decode_size, orient};
use crate::model::{Asset, AssetKind, ChromaKey, Clip, ClipContent, Project, parse_color};

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// The least colour difference a screen colour needs: below it, grey, black and white have no hue to take out.
const MIN_CHROMA: f32 = 0.04;

/// A layer's key, ready for the GPU.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// The screen's colour, SDR.
    pub color: [f32; 3],
    pub strength: f32,
    pub softness: f32,
    pub spill: f32,
}

impl Key {
    /// `None` when there is nothing to take out: no key, or a colour without a hue.
    pub fn of(key: &ChromaKey) -> Option<Key> {
        let ChromaKey::Color { color, strength, softness, spill } = key else { return None };
        let [r, g, b, _] = parse_color(color);
        has_hue([r, g, b]).then(|| Key {
            color: [r, g, b],
            strength: strength.clamp(0.0, 1.0),
            softness: softness.clamp(0.0, 1.0),
            spill: spill.clamp(0.0, 1.0),
        })
    }

    /// `transfer` is the frame's, 0 SDR, 1 PQ or 2 HLG; `hdr` draws HDR footage as HLG instead of SDR.
    pub(crate) fn uniform(&self, transfer: f32, hdr: bool) -> [[f32; 4]; 3] {
        // The share of screen in a pixel from which it is gone, and the share up to which it stays whole.
        let gone = 1.1 - 0.7 * self.strength;
        let whole = 0.95 * gone * (1.0 - self.softness).powf(2.5);
        let [r, g, b] = self.color;
        // Turned down, the strength also keeps dark clothes near the screen's colour, which look like its shadows.
        let shadows = (self.strength / 0.4).min(1.0).powi(2);
        [[r, g, b, transfer], [whole, gone, self.spill, hdr as u8 as f32], [shadows, 0.0, 0.0, 0.0]]
    }
}

/// Whether a colour has a hue the key can take out.
pub fn has_hue(rgb: [f32; 3]) -> bool {
    let [cb, cr] = chroma(rgb);
    cb.hypot(cr) >= MIN_CHROMA
}

/// BT.709 colour difference, -0.5..0.5 each.
fn chroma([r, g, b]: [f32; 3]) -> [f32; 2] {
    let y = LUMA[0] * r + LUMA[1] * g + LUMA[2] * b;
    [(b - y) / 1.8556, (r - y) / 1.5748]
}

/// Drawn after `gpu::HDR_WGSL` over a whole texture: straight alpha in, straight alpha out.
pub(crate) const KEY_WGSL: &str = r#"
struct Key {
    screen: vec4<f32>, // its SDR colour; the frame's transfer
    curve: vec4<f32>, // share of screen up to which a pixel stays whole, from which it is gone; spill; HDR footage as HLG (1) or SDR
    shade: vec4<f32>, // how much the screen's shadows go whole
};
@group(0) @binding(0) var<uniform> key: Key;
@group(0) @binding(1) var src: texture_2d<f32>;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
// How much a hue beside the screen's counts against it: yellow, orange and khaki stay, the screen's shades go.
const BESIDE = 0.25;
// Light given back to a solid pixel its spill was taken from, so skin does not get darker.
const GIVE_BACK = 0.5;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    return vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
}

fn chroma(rgb: vec3<f32>) -> vec2<f32> {
    let y = dot(rgb, LUMA);
    return vec2<f32>((rgb.b - y) / 1.8556, (rgb.r - y) / 1.5748);
}

// The mean SDR colour of the 3 by 3 pixels around `at`.
fn soft(at: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(src)) - 1;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 9; i += 1) {
        sum += textureLoad(src, clamp(at + vec2<i32>(i % 3 - 1, i / 3 - 1), vec2<i32>(0), last), 0).rgb;
    }
    let mean = sum / 9.0;
    if key.screen.w > 0.0 {
        return nuzky_hdr_to_sdr(mean, key.screen.w);
    }
    return mean;
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(src, vec2<i32>(pos.xy), 0);
    let hdr = key.screen.w > 0.0;
    var rgb = texel.rgb;
    if hdr {
        rgb = nuzky_hdr_to_sdr(rgb, key.screen.w);
    }
    let screen = key.screen.rgb;
    let hue = chroma(screen);
    let size = length(hue);
    let axis = hue / size;
    let c = chroma(rgb);
    let along = dot(c, axis);
    let beside = c.x * axis.y - c.y * axis.x;
    // Light the screen cannot have: a channel other than the screen's own that is brighter than any mix with it.
    let head = (1.0 - rgb) / max(1.0 - screen, vec3<f32>(1e-3));
    let top = max(screen.r, max(screen.g, screen.b));
    let others = select(head, vec3<f32>(10.0), screen >= vec3<f32>(top));
    let most = clamp(1.25 * min(others.r, min(others.g, others.b)), 0.0, 1.0);
    let tint = clamp((along - BESIDE * beside * beside / size) / size, 0.0, 1.0);
    let share = min(tint, most);
    // A shadow or a fold is the screen with less light: as strong a colour for its brightness as the screen itself,
    // while hair or cloth over the screen makes it paler. It goes whole, down to where dark clothes begin. Measured
    // over the pixels around, as a shadow is smooth and a single dark pixel's colour mostly noise.
    var shadow = 0.0;
    if key.shade.x > 0.0 && share > 0.2 && share < key.curve.y {
        let near = soft(vec2<i32>(pos.xy));
        let own = screen >= vec3<f32>(top);
        let left = max(dot(select(vec3<f32>(0.0), near, own), vec3<f32>(1.0)) / dot(vec3<f32>(own), screen), 1e-3);
        let strong = dot(chroma(near), axis) / size / left;
        shadow = key.shade.x * smoothstep(0.8, 1.0, strong) * smoothstep(0.35, 0.65, left);
    }
    let a = 1.0 - smoothstep(key.curve.x, key.curve.y, mix(share, 1.0, shadow));

    // Up to half of the slider takes out the screen's light that is clearly its own, and every trace of its hue where
    // the pixel holds a share of the screen; the rest takes that trace out everywhere, yellow clothes included.
    let trace = clamp(along / size, 0.0, 1.0);
    let on = min(1.0, 2.0 * key.curve.z);
    let everywhere = max(0.0, 2.0 * key.curve.z - 1.0);
    // Hair and skin are warmer than grey, so a see-through pixel holds a little more of the screen than shows.
    let mixed = smoothstep(0.0, 0.15, share);
    let through = min(1.0, 4.0 * (1.0 - a));
    let spill = on * mix(tint, trace * (1.0 + 0.15 * mixed * through), max(everywhere, mixed));
    let light = GIVE_BACK * spill * (1.0 - through) * dot(screen, LUMA);
    // What is left is the subject's share of the pixel, brought back to the subject's own colour.
    let clean = clamp(
        mix(rgb, (rgb - spill * screen + light) / max(1.0 - share * (1.0 - a), 0.15), on),
        vec3<f32>(0.0),
        vec3<f32>(1.0)
    );
    if hdr && key.curve.w > 0.0 {
        // HDR footage keeps its own light and takes over only what the key changed.
        let hlg = nuzky_hdr_to_hlg(texel.rgb, key.screen.w) + nuzky_sdr_to_hlg(clean) - nuzky_sdr_to_hlg(rgb);
        return vec4<f32>(clamp(hlg, vec3<f32>(0.0), vec3<f32>(1.0)), texel.a * a);
    }
    return vec4<f32>(clean, texel.a * a);
}
"#;

/// The longer side of the picture a screen's colour is looked for in.
const LOOK_SIDE: f32 = 320.0;
/// The share of the picture, its edges counting more, that a colour needs to be a screen.
const MIN_SHARE: f32 = 0.12;
/// Hues are counted in steps of this many degrees, each with its neighbours.
const HUE_STEP: usize = 5;
/// How far a screen's shades turn from its commonest hue, in degrees.
const HUE_REACH: f32 = 12.0;

/// The upright picture of a source at one time, in SDR as the preview shows it before the clip's own colour.
struct Look {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 3]>,
}

fn look(cache_dir: &Path, clip: &Clip, asset: &Asset, t_us: i64) -> Result<Look> {
    let mut decoder = crate::proxy::open_decoder(cache_dir, Path::new(&asset.path))?;
    let at = if asset.kind == AssetKind::Image {
        0
    } else {
        source_time(clip, t_us).clamp(0, (asset.duration_us - 1).max(0))
    };
    if at > 0 {
        decoder.seek(at)?;
    }
    let [shown, next] = decoder.frame_covering(at, [None, None])?;
    let (t, frame) = shown.or(next).with_context(|| format!("{} has no picture there", asset.name))?;
    let k = LOOK_SIDE / asset.width.max(asset.height).max(1) as f32;
    let display = (asset.width as f32 * k, asset.height as f32 * k);
    let (w, h) = decode_size(decoder.source_size(), asset.rotation, display, u32::MAX);
    let small = decoder.convert(&frame, t, w, h)?;
    let (rgba, width, height) = orient(&small.data, small.width, small.height, asset);
    // As the renderer: a log profile says how the picture encodes light, whatever its file's metadata claims.
    let log = matches!(&clip.content, ClipContent::Media { log, .. } if !log.is_none());
    let transfer = if log { Transfer::Sdr } else { small.transfer };
    let pixels = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, _]| hdr_to_sdr([r, g, b].map(|v| v as f32 / 255.0), transfer))
        .collect();
    Ok(Look { width: width as usize, height: height as usize, pixels })
}

fn clip_of<'a>(project: &'a Project, clip_id: &str) -> Result<(&'a Clip, &'a Asset)> {
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let clip = clip.with_context(|| format!("Unknown clip {clip_id}"))?;
    let asset = match &clip.content {
        ClipContent::Media { asset_id, .. } => project.asset(asset_id).filter(|a| a.kind != AssetKind::Audio),
        _ => None,
    };
    Ok((clip, asset.context("Only video and image clips have a screen to remove")?))
}

/// The colour of the green or blue screen behind the subject of a clip, `#rrggbb`, looked for near its start, middle
/// and end; `None` when no such colour covers enough of the picture.
pub fn find_screen(cache_dir: &Path, project: &Project, clip_id: &str) -> Result<Option<String>> {
    let (clip, asset) = clip_of(project, clip_id)?;
    let shares: &[i64] = if asset.kind == AssetKind::Image { &[0] } else { &[10, 50, 90] };
    let looks: Vec<Look> = shares
        .iter()
        .map(|share| look(cache_dir, clip, asset, clip.start_us + clip.duration_us * share / 100))
        .collect::<Result<_>>()?;
    Ok(screen_in(&looks).map(hex))
}

/// The clip's colour around a point of its whole upright picture, 0..1 each way, at a timeline time, `#rrggbb`.
pub fn pick_color(cache_dir: &Path, project: &Project, clip_id: &str, t_us: i64, [u, v]: [f32; 2]) -> Result<String> {
    if ![u, v].iter().all(|x| (0.0..=1.0).contains(x)) {
        bail!("The point is outside the picture");
    }
    let (clip, asset) = clip_of(project, clip_id)?;
    let look = look(cache_dir, clip, asset, t_us)?;
    let (x, y) = ((u * look.width as f32) as usize, (v * look.height as f32) as usize);
    let (x, y) = (x.min(look.width - 1), y.min(look.height - 1));
    // A patch, as a single pixel is mostly the noise of the camera.
    let around = |at: usize, most: usize| at.saturating_sub(1)..=(at + 1).min(most - 1);
    let patch: Vec<[f32; 3]> = around(y, look.height)
        .flat_map(|y| around(x, look.width).map(move |x| (x, y)))
        .map(|(x, y)| look.pixels[y * look.width + x])
        .collect();
    Ok(hex(median(patch)))
}

fn hex(rgb: [f32; 3]) -> String {
    let [r, g, b] = rgb.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn median(pixels: Vec<[f32; 3]>) -> [f32; 3] {
    std::array::from_fn(|channel| {
        let mut values: Vec<f32> = pixels.iter().map(|p| p[channel]).collect();
        values.sort_unstable_by(f32::total_cmp);
        values.get(values.len() / 2).copied().unwrap_or(0.0)
    })
}

fn screen_in(looks: &[Look]) -> Option<[f32; 3]> {
    const BINS: usize = 360 / HUE_STEP;
    let mut hues = [0.0f32; BINS];
    let mut total = 0.0;
    // Each pixel that may be a screen: its colour, hue in degrees, strength of colour and weight.
    let mut found = Vec::new();
    for look in looks {
        for (i, &rgb) in look.pixels.iter().enumerate() {
            let x = (i % look.width) as f32 / look.width as f32 * 2.0 - 1.0;
            let y = 1.0 - (i / look.width) as f32 / look.height as f32 * 2.0;
            // The subject stands in the middle and the floor is often another colour, so the sides and the top count more.
            let weight = 1.0 + 2.0 * x.abs().max(y).clamp(0.0, 1.0);
            total += weight;
            let [cb, cr] = chroma(rgb);
            let strength = cb.hypot(cr);
            if strength < 0.07 || rgb[1].max(rgb[2]) <= rgb[0] * 1.25 {
                continue;
            }
            let hue = cr.atan2(cb).to_degrees().rem_euclid(360.0);
            hues[(hue as usize / HUE_STEP).min(BINS - 1)] += weight;
            found.push((rgb, hue, strength, weight));
        }
    }
    let with_neighbours = |i: usize| hues[(i + BINS - 1) % BINS] + hues[i] + hues[(i + 1) % BINS];
    let commonest = (0..BINS).max_by(|&a, &b| with_neighbours(a).total_cmp(&with_neighbours(b)))?;
    let centre = (commonest * HUE_STEP) as f32 + HUE_STEP as f32 / 2.0;
    found.retain(|(_, hue, ..)| ((hue - centre + 180.0).rem_euclid(360.0) - 180.0).abs() <= HUE_REACH);
    if found.iter().map(|(.., weight)| weight).sum::<f32>() < MIN_SHARE * total {
        return None;
    }
    // Its well lit part: shadows and folds are shades of it, and the few strongest pixels are noise.
    found.sort_unstable_by(|a, b| a.2.total_cmp(&b.2));
    let lit = &found[found.len() * 2 / 5..(found.len() * 9 / 10).max(found.len() * 2 / 5 + 1)];
    Some(median(lit.iter().map(|(rgb, ..)| *rgb).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(pixel: impl Fn(f32, f32) -> [f32; 3]) -> Look {
        let (width, height) = (64, 36);
        let pixels = (0..width * height)
            .map(|i| pixel((i % width) as f32 / width as f32, (i / width) as f32 / height as f32))
            .collect();
        Look { width, height, pixels }
    }

    #[test]
    fn finds_an_unevenly_lit_screen_and_no_screen_in_a_room() {
        for screen in [[0.22f32, 0.63, 0.34], [0.02, 0.44, 0.95]] {
            let lit = |x: f32, y: f32| {
                let person = (x - 0.5).abs() < 0.2 && y > 0.2;
                // Falls to less than half of the light at the right edge.
                if person { [0.8, 0.6, 0.5] } else { screen.map(|v| v * (1.0 - 0.55 * x)) }
            };
            let found = screen_in(&[picture(lit)]).unwrap();
            let light = found[1] / screen[1];
            assert!((0.7..=1.0).contains(&light), "{found:?} is a dark shade of {screen:?}");
            for c in 0..3 {
                assert!((found[c] - screen[c] * light).abs() < 0.02, "{found:?} is not a shade of {screen:?}");
            }
        }
        let room = picture(|x, y| if x < 0.1 && y > 0.6 { [0.1, 0.5, 0.2] } else { [0.6, 0.55, 0.5] });
        assert_eq!(screen_in(&[room]), None, "a plant in the corner is no screen");
    }

    #[test]
    fn a_colour_without_a_hue_keys_nothing() {
        let key =
            |color: &str| Key::of(&ChromaKey::Color { color: color.into(), strength: 0.5, softness: 0.5, spill: 0.5 });
        assert!(key("#808080").is_none() && key("#ffffff").is_none() && key("#000000").is_none());
        assert!(key("#38a157").is_some() && key("#0047bb").is_some());
        assert!(Key::of(&ChromaKey::None).is_none());
    }
}
