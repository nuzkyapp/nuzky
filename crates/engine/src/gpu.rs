//! Offscreen wgpu compositor shared by preview and export.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use wgpu::util::DeviceExt;

use crate::color::{LogConversion, Lut3d};
use crate::graphics::three::draw::{Canvas, Place, Three};
use crate::key::{KEY_WGSL, Key};
use crate::media::Transfer;
use crate::model::{self, Adjust, MAX_MASKS};
use crate::stabilize::Warp;

/// HDR to SDR conversion, shared by the compositor and plugin effects, whose own names never start with `nuzky_`.
pub(crate) const HDR_WGSL: &str = r#"
const nuzky_bt2020_luma = vec3<f32>(0.2627, 0.678, 0.0593);
// Linear BT.2020 to BT.709 primaries; columns are the BT.2020 red, green and blue.
const nuzky_bt2020_to_bt709 = mat3x3<f32>(
    vec3<f32>(1.6605, -0.1246, -0.0182),
    vec3<f32>(-0.5876, 1.1329, -0.1006),
    vec3<f32>(-0.0728, -0.0083, 1.1187),
);
// HDR scene light to SDR: luminance to this power, with a toe that keeps near-black deep.
const nuzky_hdr_power = 0.93;
const nuzky_hdr_toe = 0.0014;

fn nuzky_pq_to_nits(e: vec3<f32>) -> vec3<f32> {
    let p = pow(e, vec3<f32>(1.0 / 78.84375));
    return 10000.0 * pow(max(p - 0.8359375, vec3<f32>(0.0)) / (18.8515625 - 18.6875 * p), vec3<f32>(1.0 / 0.1593017578125));
}

// PQ or HLG BT.2020 colour to SDR BT.709, encoded for a BT.1886 display like SDR video.
//
// iPhones record HLG, so HDR shows the way Apple's own SDR conversion (AVFoundation) shows HLG, from scene
// light. The power and the toe are fitted to its output, 2/255 off on average on skin tones. Tone mapping
// the light of a 1000 nit display instead shows midtones about 17 levels brighter and less saturated than
// Apple's, so footage looks flat next to the phone. PQ (HDR10 from Android phones) first becomes the scene
// light it shows on a 1000 nit display, as BT.2100 converts PQ to HLG, so one scene shot on either phone
// looks the same; it clips above 1000 nits. One gain from luminance scales the colour, so hue and
// saturation stay.
fn nuzky_hdr_to_sdr(rgb: vec3<f32>, transfer: f32) -> vec3<f32> {
    let e = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    var scene: vec3<f32>;
    if transfer < 1.5 {
        // The inverse of HLG's OOTF (system gamma 1.2) on display light relative to 1000 nits.
        let display = nuzky_pq_to_nits(e) / 1000.0;
        scene = display * pow(max(dot(display, nuzky_bt2020_luma), 1e-6), -1.0 / 6.0);
    } else {
        scene = select((exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0, e * e / 3.0, e <= vec3<f32>(0.5));
    }
    let y = max(dot(scene, nuzky_bt2020_luma), 1e-6);
    let lum = pow(y, nuzky_hdr_power);
    let sdr = clamp(nuzky_bt2020_to_bt709 * (scene * (lum / y * lum / (lum + nuzky_hdr_toe))), vec3<f32>(0.0), vec3<f32>(1.0));
    return pow(sdr, vec3<f32>(1.0 / 2.4));
}

// Linear BT.709 to BT.2020 primaries; columns are the BT.709 red, green and blue.
const nuzky_bt709_to_bt2020 = mat3x3<f32>(
    vec3<f32>(0.6274, 0.0691, 0.0164),
    vec3<f32>(0.3293, 0.9195, 0.0880),
    vec3<f32>(0.0433, 0.0114, 0.8956),
);

// HLG's OETF from scene light, 0..1.
fn nuzky_hlg_oetf(scene: vec3<f32>) -> vec3<f32> {
    let e = clamp(scene, vec3<f32>(0.0), vec3<f32>(1.0));
    let log_part = 0.17883277 * log(max(12.0 * e - 0.28466892, vec3<f32>(1e-6))) + 0.55991073;
    return select(log_part, sqrt(3.0 * e), e <= vec3<f32>(1.0 / 12.0));
}

// BT.2020 light on HLG's nominal 1000 nit display, 1 at 1000 nits, as HLG: the inverse of its OOTF (system gamma 1.2),
// then its OETF. Light above 1000 nits clips, as BT.2100 converts PQ to HLG.
fn nuzky_display_to_hlg(display: vec3<f32>) -> vec3<f32> {
    let d = clamp(display, vec3<f32>(0.0), vec3<f32>(1.0));
    return nuzky_hlg_oetf(d * pow(max(dot(d, nuzky_bt2020_luma), 1e-6), -1.0 / 6.0));
}

// SDR BT.709 colour, encoded for a BT.1886 display, as HLG BT.2020 with its white at HDR reference white, 203 nits or
// 75 % HLG, where BT.2408 puts graphics and SDR in HDR. `gpu::sdr_to_hlg` is the same on the CPU.
fn nuzky_sdr_to_hlg(rgb: vec3<f32>) -> vec3<f32> {
    let linear = pow(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.4));
    return nuzky_display_to_hlg(nuzky_bt709_to_bt2020 * linear * 0.203);
}

// PQ or HLG BT.2020 colour as HLG for an HDR export: HLG stays as recorded, and PQ becomes the light it shows on a 1000
// nit display.
fn nuzky_hdr_to_hlg(rgb: vec3<f32>, transfer: f32) -> vec3<f32> {
    if transfer < 1.5 {
        return nuzky_display_to_hlg(nuzky_pq_to_nits(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0))) / 1000.0);
    }
    return rgb;
}
"#;

/// `nuzky_sdr_to_hlg` of the compositor for colours given to it.
pub(crate) fn sdr_to_hlg(rgb: [f32; 3]) -> [f32; 3] {
    const TO_2020: [[f32; 3]; 3] = [[0.6274, 0.3293, 0.0433], [0.0691, 0.9195, 0.0114], [0.0164, 0.0880, 0.8956]];
    const LUMA: [f32; 3] = [0.2627, 0.678, 0.0593];
    let linear = rgb.map(|v| v.clamp(0.0, 1.0).powf(2.4));
    let display = TO_2020.map(|row| (row[0] * linear[0] + row[1] * linear[1] + row[2] * linear[2]) * 0.203);
    let y = (LUMA[0] * display[0] + LUMA[1] * display[1] + LUMA[2] * display[2]).max(1e-6);
    display.map(|d| {
        let e = (d * y.powf(-1.0 / 6.0)).clamp(0.0, 1.0);
        if e <= 1.0 / 12.0 {
            (3.0 * e).sqrt()
        } else {
            0.17883277 * (12.0 * e - 0.28466892).max(1e-6).ln() + 0.559_910_7
        }
    })
}

/// `nuzky_hdr_to_sdr` of the compositor for one colour, encoded as `transfer` says; SDR stays as it is.
pub(crate) fn hdr_to_sdr(rgb: [f32; 3], transfer: Transfer) -> [f32; 3] {
    const LUMA: [f32; 3] = [0.2627, 0.678, 0.0593];
    const TO_709: [[f32; 3]; 3] = [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let e = rgb.map(|v| v.clamp(0.0, 1.0));
    let scene = match transfer {
        Transfer::Sdr => return rgb,
        Transfer::Pq => {
            let display = e.map(|v| {
                let p = v.powf(1.0 / 78.84375);
                10.0 * ((p - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * p)).powf(1.0 / 0.159_301_76)
            });
            let gain = dot(display, LUMA).max(1e-6).powf(-1.0 / 6.0);
            display.map(|v| v * gain)
        }
        Transfer::Hlg => {
            e.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.559_910_7) / 0.17883277).exp() + 0.28466892) / 12.0 })
        }
    };
    let y = dot(scene, LUMA).max(1e-6);
    let lum = y.powf(0.93);
    let gain = lum / y * lum / (lum + 0.0014);
    TO_709.map(|row| (dot(row, scene) * gain).clamp(0.0, 1.0).powf(1.0 / 2.4))
}

/// One step of shrinking what effects drew to the size the layer is shown at, by at most `SHRINK_STEP` per side. Each
/// output pixel averages, in premultiplied colour, every texel of the area it covers weighted by how much of it lies
/// inside, so lines finer than the output blend instead of being skipped. The source is the top-left `size` of its
/// texture, as earlier steps leave it.
const SHRINK: &str = r#"
struct Shrink {
    ratio: vec2<f32>, // texels per output pixel
    size: vec2<f32>,
};
@group(0) @binding(0) var<uniform> shrink: Shrink;
@group(0) @binding(1) var src: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    return vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let lo = floor(pos.xy) * shrink.ratio;
    let hi = min(lo + shrink.ratio, shrink.size);
    let first = vec2<i32>(floor(lo));
    let last = min(vec2<i32>(ceil(hi)) - 1, vec2<i32>(shrink.size) - 1);
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var y = first.y; y <= last.y; y += 1) {
        let wy = min(hi.y, f32(y + 1)) - max(lo.y, f32(y));
        for (var x = first.x; x <= last.x; x += 1) {
            let w = (min(hi.x, f32(x + 1)) - max(lo.x, f32(x))) * wy;
            let c = textureLoad(src, vec2<i32>(x, y), 0);
            sum += vec4<f32>(c.rgb * c.a, c.a) * w;
            weight += w;
        }
    }
    let c = sum / max(weight, 1e-6);
    return vec4<f32>(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0), c.a);
}
"#;

/// The most one shrink step divides a side by: at most 25 texels per output pixel, and a 4K picture shown at 60 pixels
/// wide takes three steps.
const SHRINK_STEP: u32 = 4;

/// How an export and a saved frame find how far a point is from a mask's edge. A graphics driver rounds `NEAR_SIDES`
/// differently, which moves a few pixels of the edge by a level, so an export keeps to this one.
const EVERY_SIDE: &str = r#"
// Distance from the straight-sided shape through a mask's corners, negative inside: the nearest of its sides, and
// inside where a line from `p` crosses them an odd number of times. A shape the same on both sides, from its first
// corner at the top, needs only the right one.
fn corners_distance(at: vec2<f32>, half: vec2<f32>, mask: Cut, even: bool) -> f32 {
    let first = i32(mask.role.y);
    let count = i32(mask.role.z);
    let p = vec2<f32>(select(at.x, abs(at.x), even), at.y);
    let sides = select(count, count / 2, even);
    var nearest = 1e20;
    var inside = false;
    var a = (cut_point(first) * 2.0 - 1.0) * half;
    for (var i = 1; i <= sides; i += 1) {
        let b = (cut_point(first + i % count) * 2.0 - 1.0) * half;
        let side = b - a;
        let to = p - a;
        let off = to - side * clamp(dot(to, side) / max(dot(side, side), 1e-6), 0.0, 1.0);
        nearest = min(nearest, dot(off, off));
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + side.x * (p.y - a.y) / side.y {
            inside = !inside;
        }
        a = b;
    }
    return select(sqrt(nearest), -sqrt(nearest), inside);
}
"#;

/// The same for the preview, several times faster.
const NEAR_SIDES: &str = r#"
// As `EVERY_SIDE`, looking only at the sides near the band `p` lies in; the others are farther than the mask's edge
// fades, where the exact distance shows nothing.
fn corners_distance(at: vec2<f32>, half: vec2<f32>, mask: Cut, even: bool) -> f32 {
    let p = vec2<f32>(select(at.x, abs(at.x), even), at.y);
    let first = i32(mask.role.y);
    let count = i32(mask.role.z);
    let band = i32(mask.role.w) + clamp(i32(floor((p.y - mask.bands.x) * mask.bands.y)), 0, BANDS - 1);
    let pair = layer.cut_bands[band / 2];
    var near = select(pair.xy, pair.zw, band % 2 == 1);
    var nearest = 1e20;
    var inside = false;
    while any(near != vec2<u32>(0u)) {
        var i = 0;
        if near.x != 0u {
            i = i32(firstTrailingBit(near.x));
            near.x &= near.x - 1u;
        } else {
            i = 32 + i32(firstTrailingBit(near.y));
            near.y &= near.y - 1u;
        }
        let a = (cut_point(first + i) * 2.0 - 1.0) * half;
        let b = (cut_point(first + (i + 1) % count) * 2.0 - 1.0) * half;
        let side = b - a;
        let to = p - a;
        let off = to - side * clamp(dot(to, side) / max(dot(side, side), 1e-6), 0.0, 1.0);
        nearest = min(nearest, dot(off, off));
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + side.x * (p.y - a.y) / side.y {
            inside = !inside;
        }
    }
    return select(sqrt(nearest), -sqrt(nearest), inside);
}
"#;

const SHADER: &str = r#"
struct Layer {
    corners: array<vec4<f32>, 4>, // xy = clip-space position, zw = uv
    local: array<vec4<f32>, 4>, // xy = output pixels from the centre of the visible part
    recorded: array<vec4<f32>, 4>, // xy = uv in the picture as recorded, which effects may already have steadied
    // opacity, transfer (0 SDR, 1 PQ, 2 HLG), compare: output x left of which no adjustments apply, output HLG (1) or SDR
    opacity: vec4<f32>,
    adjust: vec4<f32>,
    effects: vec4<f32>,
    grading: vec4<f32>, // exposure, tint, highlights, shadows
    clip: vec4<f32>,
    mask: vec4<f32>, // half width and height of the visible part, corner radius, border width; no mask at 0 width
    border: vec4<f32>, // premultiplied border colour
    shadow: vec4<f32>, // opacity, blur, offset down
    // fill behind the person: 0 none, 1 footage, 2 colour, 3 picture; footage: its own transfer, or picture scale; the
    // fill shows wherever the picture is see-through (1), as a chroma key leaves it, instead of around the person, or both (2)
    matte: vec4<f32>,
    fill: vec4<f32>, // premultiplied fill colour
    color: vec4<f32>, // log profile on (1) or off, the LUT's strength, the LUT on (1) or off
    log_rows: array<vec4<f32>, 3>, // the log profile's primaries to BT.2020, by rows
    cutout: vec4<f32>, // how many masks; the layer's width and height in output pixels
    // A shape drawn instead of the image: 0 none, 1 rectangle, 2 rounded rectangle, 3 ellipse, 4 arrow, 5 line; its
    // outline or thickness in output pixels; a rounded rectangle's radius as a share of half its shorter side
    vector: vec4<f32>,
    vector_half: vec4<f32>, // half the whole layer's width and height, an arrow's head length and half width, in output pixels
    vector_fill: vec4<f32>, // premultiplied
    vector_stroke: vec4<f32>, // premultiplied
    // Output pixels: the centre and radius of the part a transition shows; 1 inside a circle, 2 outside it, 3 inside a
    // band down the centre, 4 outside it, 0 everywhere
    reveal: vec4<f32>,
    cuts: array<Cut, MAX_MASKS>,
    cut_points: array<vec4<f32>, MAX_MASKS * CORNERS_EACH / 2>, // the corners of the masks drawn by them, two in each, 0..1 of the mask's box
    cut_bands: array<vec4<u32>, MAX_MASKS * BANDS / 2>, // the sides near each band across those masks as bits, two bands in each
};
// One of the layer's masks.
struct Cut {
    // 1 circle, 2 rectangle, 3 linear, 4 mirror, 5 through its corners, 6 the same on both sides; inverted (1); feather in output pixels; turn in radians
    shape: vec4<f32>,
    at: vec4<f32>, // its centre in the whole layer, upright, 0..1; its half width and height in output pixels
    role: vec4<f32>, // takes away (1); its first corner, how many it has and its first band
    bands: vec4<f32>, // where the bands across the mask start, in output pixels from its centre, and how many go into a pixel
};
@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var matte_tex: texture_2d<f32>; // the person in alpha, over the same uv as tex
@group(0) @binding(3) var fill_tex: texture_2d<f32>;
@group(0) @binding(4) var log_curve: texture_1d<f32>; // scene light of the log profile's 0..1 signal (`crate::color`)
@group(0) @binding(5) var file_lut: texture_3d<f32>; // the LUT the user imported

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) layer_uv: vec2<f32>, // where in the whole layer, upright, 0..1
    @location(3) recorded: vec2<f32>, // where in the person's matte and the footage behind them
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let c = layer.corners[i];
    var out: VsOut;
    out.pos = vec4<f32>(c.xy, 0.0, 1.0);
    out.uv = c.zw;
    out.local = layer.local[i].xy;
    out.layer_uv = layer.local[i].zw;
    out.recorded = layer.recorded[i].xy;
    return out;
}

// Signed distance from a box with rounded corners centred on 0, negative inside.
fn rounded_box(p: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn cut_point(i: i32) -> vec2<f32> {
    let pair = layer.cut_points[i / 2];
    return select(pair.xy, pair.zw, i % 2 == 1);
}

// How much of the layer one mask shows at `layer_uv`, the edge fading over the feather centred on it.
fn cut(mask: Cut, layer_uv: vec2<f32>) -> f32 {
    let offset = (layer_uv - mask.at.xy) * layer.cutout.yz;
    // Into the shape's own axes, turned back by its clockwise turn.
    let c = cos(mask.shape.w);
    let s = sin(mask.shape.w);
    let p = vec2<f32>(c * offset.x + s * offset.y, c * offset.y - s * offset.x);
    let half = max(mask.at.zw, vec2<f32>(1e-3));
    let w = max(mask.shape.z, 1.0);
    var d = p.y;
    if mask.shape.x < 1.5 {
        // Distance from an ellipse, close to exact near its edge (Inigo Quilez's approximation).
        let k0 = length(p / half);
        let k1 = length(p / (half * half));
        d = select(-min(half.x, half.y), k0 * (k0 - 1.0) / k1, k1 > 0.0);
    } else if mask.shape.x < 2.5 {
        d = rounded_box(p, half, 0.0);
    } else if mask.shape.x > 4.5 {
        d = length(max(abs(p) - half, vec2<f32>(0.0)));
        if d < w {
            d = corners_distance(p, half, mask, mask.shape.x > 5.5);
        }
    } else if mask.shape.x > 3.5 {
        d = abs(p.y) - half.y;
    }
    let shown = 1.0 - smoothstep(-w / 2.0, w / 2.0, d);
    return select(shown, 1.0 - shown, mask.shape.y > 0.5);
}

// How much of the layer its masks show together: each joins what the ones before it show or takes itself out of it. A
// first one that takes away takes from the whole layer.
fn cutout(layer_uv: vec2<f32>) -> f32 {
    var shown = select(0.0, 1.0, layer.cuts[0].role.x > 0.5);
    for (var i = 0; i < i32(layer.cutout.x); i += 1) {
        let part = cut(layer.cuts[i], layer_uv);
        shown = select(shown + part - shown * part, shown * (1.0 - part), layer.cuts[i].role.x > 0.5);
    }
    return shown;
}

// Distance from an ellipse centred on 0, negative inside: the nearest point of its edge found by a few steps along it
// (Chris Rhodes' method), exact enough on any ellipse that an outline inside it stays as wide all round.
fn ellipse_distance(p: vec2<f32>, half: vec2<f32>) -> f32 {
    let q = abs(p);
    let ab = max(half, vec2<f32>(1e-3));
    let squash = ab.x * ab.x - ab.y * ab.y;
    var t = vec2<f32>(0.70710678);
    for (var i = 0; i < 4; i += 1) {
        let e = vec2<f32>(squash / ab.x, -squash / ab.y) * t * t * t;
        let r = length(ab * t - e);
        let d = q - e;
        t = clamp((d * r / max(length(d), 1e-6) + e) / ab, vec2<f32>(0.0), vec2<f32>(1.0));
        t /= max(length(t), 1e-6);
    }
    let distance = length(q - ab * t);
    return select(distance, -distance, dot(q / ab, q / ab) < 1.0);
}

fn segment_distance(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    return length(pa - ba * clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0));
}

// Distance from a triangle with its tip on 0, `q.y` long down the y axis and `q.x` wide each side of it at its base,
// negative inside (Inigo Quilez's isosceles triangle).
fn triangle_distance(p: vec2<f32>, q: vec2<f32>) -> f32 {
    let x = vec2<f32>(abs(p.x), p.y);
    let a = x - q * clamp(dot(x, q) / dot(q, q), 0.0, 1.0);
    let b = x - q * vec2<f32>(clamp(x.x / q.x, 0.0, 1.0), 1.0);
    let d = min(vec2<f32>(dot(a, a), x.y * q.x - x.x * q.y), vec2<f32>(dot(b, b), q.y - x.y));
    return -sqrt(d.x) * sign(d.y);
}

// The shape a layer draws instead of its image at `layer_uv`, premultiplied: coverage comes from the distance to its
// edge in output pixels, so the edge is sharp and the outline as wide at any size. `visible` is how much of the pixel
// the crop leaves.
fn vector(layer_uv: vec2<f32>, visible: f32) -> vec4<f32> {
    let half = layer.vector_half.xy;
    let p = (layer_uv - 0.5) * 2.0 * half;
    let kind = layer.vector.x;
    let stroke = layer.vector.y;
    if kind > 3.5 {
        let r = stroke / 2.0;
        let tail = vec2<f32>(min(r - half.x, 0.0), 0.0);
        var d = 0.0;
        if kind < 4.5 {
            let head = max(layer.vector_half.zw, vec2<f32>(1e-3));
            // The shaft ends flat inside the head, so no seam shows between them and nothing passes the tip, however
            // short and thick the arrow.
            let front = half.x - head.x * 0.5;
            let shaft = max(segment_distance(p, tail, vec2<f32>(max(front, tail.x), 0.0)) - r, p.x - front);
            let tip = triangle_distance(vec2<f32>(p.y, half.x - p.x), vec2<f32>(head.y, head.x));
            d = min(shaft, tip);
        } else {
            d = segment_distance(p, tail, vec2<f32>(max(half.x - r, 0.0), 0.0)) - r;
        }
        return layer.vector_stroke * min(clamp(0.5 - d, 0.0, 1.0), visible);
    }
    var d = 0.0;
    if kind < 2.5 {
        d = rounded_box(p, half, layer.vector.z * min(half.x, half.y));
    } else {
        d = ellipse_distance(p, half);
    }
    let outer = min(clamp(0.5 - d, 0.0, 1.0), visible);
    // The fill ends where the outline starts, so their shared edge is smoothed once.
    let inner = min(select(outer, clamp(0.5 - d - stroke, 0.0, 1.0), stroke > 0.0), visible);
    return layer.vector_fill * inner + layer.vector_stroke * (outer - inner);
}

const BT709_LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

// g * x / (1 + (g - 1) * x) keeps 0 and 1, has slope g at 0 and 1 / g at 1, and rises for every g > 0.
fn bend(x: vec3<f32>, g: f32) -> vec3<f32> {
    return g * x / (1.0 + (g - 1.0) * x);
}

// `crate::color`'s display rendering of scene light, 0.18 being 18 % grey.
const TONE_POWER = 1.763696;
const TONE_KNEE = 0.300731;
const TONE_GAIN = 1.002262;

fn log_scene(s: f32) -> f32 {
    let n = i32(textureDimensions(log_curve));
    let p = clamp(s, 0.0, 1.0) * f32(n - 1);
    let i = min(i32(floor(p)), n - 2);
    return mix(textureLoad(log_curve, i, 0).r, textureLoad(log_curve, i + 1, 0).r, p - f32(i));
}

// A log profile's picture in normal colour, as `color::Conversion::apply`: scene light in BT.2020 tone mapped per
// channel, then BT.709 without what lies below 0, brought under 1 towards its luma and encoded for the screen.
fn log_to_display(rgb: vec3<f32>) -> vec3<f32> {
    let light = vec3<f32>(log_scene(rgb.r), log_scene(rgb.g), log_scene(rgb.b));
    let scene = vec3<f32>(dot(layer.log_rows[0].xyz, light), dot(layer.log_rows[1].xyz, light), dot(layer.log_rows[2].xyz, light));
    let x = pow(max(scene, vec3<f32>(0.0)), vec3<f32>(TONE_POWER));
    let display = fit(max(nuzky_bt2020_to_bt709 * (TONE_GAIN * x / (x + TONE_KNEE)), vec3<f32>(0.0)));
    return pow(clamp(display, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.4));
}

// Trilinear lookup of a LUT over 0..1, red along x, green along y and blue along z, as `Lut3d::sample` does.
fn lut3d(t: texture_3d<f32>, rgb: vec3<f32>) -> vec3<f32> {
    let n = vec3<i32>(textureDimensions(t));
    let p = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * vec3<f32>(n - 1);
    let i = min(vec3<i32>(floor(p)), n - 2);
    let f = p - vec3<f32>(i);
    let row = array<vec3<f32>, 4>(
        mix(textureLoad(t, i, 0).rgb, textureLoad(t, i + vec3<i32>(1, 0, 0), 0).rgb, f.x),
        mix(textureLoad(t, i + vec3<i32>(0, 1, 0), 0).rgb, textureLoad(t, i + vec3<i32>(1, 1, 0), 0).rgb, f.x),
        mix(textureLoad(t, i + vec3<i32>(0, 0, 1), 0).rgb, textureLoad(t, i + vec3<i32>(1, 0, 1), 0).rgb, f.x),
        mix(textureLoad(t, i + vec3<i32>(0, 1, 1), 0).rgb, textureLoad(t, i + vec3<i32>(1, 1, 1), 0).rgb, f.x),
    );
    return mix(mix(row[0], row[1], f.y), mix(row[2], row[3], f.y), f.z);
}

// Brings colour into 0..1 by moving it towards its own luma, keeping hue and luma where clipping each
// channel apart would shift the hue; light that cannot fit becomes white.
fn fit(rgb: vec3<f32>) -> vec3<f32> {
    let y = clamp(dot(rgb, BT709_LUMA), 0.0, 1.0);
    let hi = max(max(rgb.r, rgb.g), rgb.b);
    let lo = min(min(rgb.r, rgb.g), rgb.b);
    let k = min(1.0, min((1.0 - y) / max(hi - y, 1e-6), y / max(y - lo, 1e-6)));
    return y + (rgb - y) * k;
}

fn premultiplied_texel(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    let c = textureLoad(tex, clamp(p, vec2<i32>(0), size - 1), 0);
    return select(vec4<f32>(c.rgb * c.a, c.a), c, layer.effects.z > 0.0);
}

// Bilinear filtering of premultiplied colour, so the colour of transparent texels cannot darken
// soft edges. Textures hold straight alpha except the premultiplied transition intermediate.
fn sample_premultiplied(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(tex));
    let p = uv * vec2<f32>(size) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let top = mix(premultiplied_texel(i, size), premultiplied_texel(i + vec2<i32>(1, 0), size), f.x);
    let bottom = mix(premultiplied_texel(i + vec2<i32>(0, 1), size), premultiplied_texel(i + 1, size), f.x);
    return mix(top, bottom, f.y);
}

// Bilinear premultiplied colour of a texture holding straight alpha.
fn sample_straight(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t));
    let p = uv * vec2<f32>(size) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    var texels: array<vec4<f32>, 4>;
    for (var k = 0; k < 4; k += 1) {
        let c = textureLoad(t, clamp(i + vec2<i32>(k % 2, k / 2), vec2<i32>(0), size - 1), 0);
        texels[k] = vec4<f32>(c.rgb * c.a, c.a);
    }
    return mix(mix(texels[0], texels[1], f.x), mix(texels[2], texels[3], f.x), f.y);
}

// How much of the person covers `uv`: the matte's alpha, at about the frame's own size, filtered between its pixels.
fn person(uv: vec2<f32>) -> f32 {
    return sample_straight(matte_tex, uv).a;
}

// The fill behind the person at a point, premultiplied.
fn fill_at(uv: vec2<f32>, layer_uv: vec2<f32>) -> vec4<f32> {
    if layer.matte.x < 1.5 {
        let f = sample_straight(fill_tex, uv);
        if layer.matte.y > 0.0 {
            // HDR footage behind a picture its effects already made SDR is tone mapped on its own.
            let rgb = select(vec3<f32>(0.0), f.rgb / f.a, f.a > 0.0);
            return vec4<f32>(nuzky_hdr_to_sdr(rgb, layer.matte.y) * f.a, f.a);
        }
        return f;
    } else if layer.matte.x < 2.5 {
        return layer.fill;
    }
    let f = sample_straight(fill_tex, 0.5 + (layer_uv - 0.5) * layer.matte.yz);
    if layer.opacity.w > 0.0 {
        let rgb = select(vec3<f32>(0.0), f.rgb / f.a, f.a > 0.0);
        return vec4<f32>(nuzky_sdr_to_hlg(rgb) * f.a, f.a);
    }
    return f;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    if in.pos.x < layer.clip.x || in.pos.y < layer.clip.y || in.pos.x >= layer.clip.z || in.pos.y >= layer.clip.w {
        discard;
    }
    let matte = layer.matte.x > 0.5;
    // A colour or picture shows as picked, after the clip's own adjustments.
    let picked = layer.matte.x > 1.5;
    let drawn = layer.vector.x > 0.5;
    var c: vec4<f32>;
    if drawn {
        let cropped = clamp(0.5 - rounded_box(in.local, layer.mask.xy, 0.0), 0.0, 1.0);
        c = vector(in.layer_uv, select(1.0, cropped, layer.mask.x > 0.0));
    } else {
        c = sample_premultiplied(in.uv);
    }
    var person_a = 1.0;
    // What a blur transition takes of a picked fill, added after the adjustments.
    var picked_fill = vec4<f32>(0.0);
    if layer.effects.y > 0.0 {
        let step = vec2<f32>(layer.effects.y) / vec2<f32>(textureDimensions(tex));
        c = vec4<f32>(0.0);
        for (var y = -2; y <= 2; y += 1) {
            for (var x = -2; x <= 2; x += 1) {
                let offset = vec2<f32>(f32(x), f32(y)) * step;
                var tap = sample_premultiplied(in.uv + offset);
                if layer.matte.w > 1.5 {
                    tap *= person(in.recorded + offset);
                }
                if layer.matte.w > 0.0 {
                    picked_fill += fill_at(in.recorded + offset, in.layer_uv + offset) * (1.0 - tap.a) / 25.0;
                } else if matte {
                    // A blur transition blurs the finished picture, so no part of the room shows around the person.
                    let a = person(in.recorded + offset);
                    let fill = fill_at(in.recorded + offset, in.layer_uv + offset) * (1.0 - a);
                    tap *= a;
                    if picked {
                        picked_fill += fill / 25.0;
                    } else {
                        tap += fill;
                    }
                }
                c += tap / 25.0;
            }
        }
    } else if matte && layer.matte.w == 0.0 {
        person_a = person(in.recorded);
        if layer.matte.x < 1.5 {
            // The blurred footage is the clip's own picture: tone mapped and adjusted with the person.
            c = c * person_a + fill_at(in.recorded, in.layer_uv) * (1.0 - person_a);
        }
    } else if layer.matte.w > 1.5 {
        c *= person(in.recorded);
    }
    var rgb = c.rgb;
    // Left of the compare line the clip shows as recorded, without its log profile, LUT and adjustments.
    let graded = in.pos.x >= layer.opacity.z;
    let adjusting = graded
        && (any(layer.adjust != vec4<f32>(0.0)) || any(layer.grading != vec4<f32>(0.0)) || layer.effects.x != 0.0 || layer.effects.w != 0.0);
    let hdr = layer.opacity.y > 0.0;
    let hdr_out = layer.opacity.w > 0.0;
    let log = graded && layer.color.x > 0.0;
    let file = graded && layer.color.z > 0.0;
    if adjusting || hdr || log || file || hdr_out {
        // Tone mapping, LUTs and adjustments work on straight colour.
        rgb = select(vec3<f32>(0.0), rgb / c.a, c.a > 0.0);
        if hdr_out && !log && !file {
            // An HDR export keeps the light of HDR footage, and puts SDR, text and pictures at reference white.
            if hdr {
                rgb = nuzky_hdr_to_hlg(rgb, layer.opacity.y);
            } else {
                rgb = nuzky_sdr_to_hlg(rgb);
            }
        } else {
            if hdr {
                rgb = nuzky_hdr_to_sdr(rgb, layer.opacity.y);
            }
            if log {
                rgb = log_to_display(rgb);
            }
            if file {
                rgb = mix(rgb, lut3d(file_lut, rgb), layer.color.y);
            }
            // A log profile and a LUT make SDR colour, so an HDR export shows their clip as SDR.
            if hdr_out {
                rgb = nuzky_sdr_to_hlg(rgb);
            }
        }
        if adjusting {
            // Every control scales or bends the picture instead of adding a constant to it, so black stays black
            // apart from fade, and each is the identity at 0. `fit` keeps colour in 0..1 where clipping each
            // channel would shift its hue.
            const STOPS = 2.0;
            // Pulled down, contrast and brightness bend by fewer stops: at 2 they stretched the tones next to
            // clipped white into a hard-edged patch with contour rings.
            const CONTRAST_DOWN_STOPS = 1.0;
            const BRIGHTNESS_DOWN_STOPS = 1.25;
            const TEMPERATURE = vec3<f32>(1.15, 0.15, -1.15);
            const TINT = vec3<f32>(0.9, -0.9, 0.9);
            const TONE_STOPS = 1.25;
            const HIGHLIGHTS_DIM = 0.2;
            const FADE_BLACK = 0.25;
            const FADE_WHITE = 0.05;
            // White balance and exposure are gains on linear light, the 2.4 power of the colour here. The white
            // balance gains keep luma, so warming does not brighten. Keeping luma alone takes green down when
            // warming and up when cooling, which turned skin red or olive; green following red a little keeps the
            // hue of skin. At 1.15 and 0.9 they move red against blue on 18 % grey as far as the additive shift
            // they replaced.
            let wb = exp2(layer.adjust.w * TEMPERATURE + layer.grading.y * TINT);
            rgb = fit(rgb * pow(wb / dot(wb, BT709_LUMA) * exp2(layer.grading.x * STOPS), vec3<f32>(1.0 / 2.4)));
            // Contrast is an S-curve around mid grey, slope 4^c there and 4^-c at black and white (2^c and 2^-c
            // pulled down), so nothing clips. It moves only the brightest and darkest channel and puts the middle
            // one at the same place between them, which keeps the hue; saturation follows contrast as on film.
            let hi = max(max(rgb.r, rgb.g), rgb.b);
            let lo = min(min(rgb.r, rgb.g), rgb.b);
            let d = 2.0 * vec3<f32>(hi, lo, 0.0) - 1.0;
            let c = layer.adjust.y;
            let s = 0.5 + 0.5 * sign(d) * bend(abs(d), exp2(c * select(STOPS, CONTRAST_DOWN_STOPS, c < 0.0)));
            rgb = s.y + (rgb - lo) * (s.x - s.y) / max(hi - lo, 1e-6);
            // Shadows expose tones below mid grey by up to 1.25 stops and highlights the distance to white above
            // it, both keeping black and mid grey. Highlights pulled down also dim the tones above 70 % by up to a
            // fifth, white included, so a bright sky gets its tone back. Brightness bends luma between black and
            // white, which stay, and moves mid grey. All of them work on luma and scale the colour with it, so a
            // lighter shadow keeps its colour instead of turning grey.
            let y = dot(rgb, BT709_LUMA);
            let h = layer.grading.z;
            let toned = select(
                y * exp2(TONE_STOPS * layer.grading.w * (1.0 - smoothstep(0.0, 0.5, y))),
                (1.0 - (1.0 - y) * exp2(-TONE_STOPS * h * smoothstep(0.5, 1.0, y)))
                    * (1.0 + HIGHLIGHTS_DIM * min(h, 0.0) * smoothstep(0.7, 1.0, y)),
                y > 0.5
            );
            let b = layer.adjust.x;
            rgb *= bend(vec3<f32>(toned), exp2(b * select(STOPS, BRIGHTNESS_DOWN_STOPS, b < 0.0))).x / max(y, 1e-6);
            let luma = dot(rgb, BT709_LUMA);
            rgb = fit(mix(vec3<f32>(luma), rgb, 1.0 + layer.adjust.z));
            // Fade maps black to 0.25 and white to 0.95 at full strength, without changing hue.
            rgb = rgb * (1.0 - layer.effects.w * (FADE_BLACK + FADE_WHITE)) + layer.effects.w * FADE_BLACK;
            let edge = smoothstep(0.2, 0.72, distance(in.layer_uv, vec2<f32>(0.5)));
            rgb *= 1.0 - edge * layer.effects.x * 0.85;
        }
        rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * c.a;
    }
    var color = vec4<f32>(rgb, c.a);
    if picked && layer.effects.y <= 0.0 && layer.matte.w > 0.0 {
        color += fill_at(in.recorded, in.layer_uv) * (1.0 - color.a);
    } else if picked && layer.effects.y <= 0.0 {
        color = color * person_a + fill_at(in.recorded, in.layer_uv) * (1.0 - person_a);
    } else if picked {
        color += picked_fill;
    }
    if layer.mask.x > 0.0 && !drawn {
        // Coverage of the visible part and of it with the border, smoothed over one pixel.
        let d = rounded_box(in.local, layer.mask.xy, layer.mask.z);
        let inside = clamp(0.5 - d, 0.0, 1.0);
        let bordered = clamp(0.5 - d + layer.mask.w, 0.0, 1.0);
        color = color * inside + layer.border * (bordered - inside);
        if layer.shadow.x > 0.0 {
            let outer = layer.mask.xy + layer.mask.w;
            let s = rounded_box(in.local - vec2<f32>(0.0, layer.shadow.z), outer, layer.mask.z + layer.mask.w);
            color += vec4<f32>(0.0, 0.0, 0.0, layer.shadow.x * (1.0 - smoothstep(-layer.shadow.y, layer.shadow.y, s))) * (1.0 - color.a);
        }
    }
    if layer.cutout.x > 0.5 {
        color *= cutout(in.layer_uv);
    }
    if layer.reveal.w > 0.5 {
        let off = in.pos.xy - layer.reveal.xy;
        let inside = clamp(layer.reveal.z - select(length(off), abs(off.x), layer.reveal.w > 2.5) + 0.5, 0.0, 1.0);
        color *= select(inside, 1.0 - inside, layer.reveal.w == 2.0 || layer.reveal.w == 4.0);
    }
    return color * layer.opacity.x;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniform {
    corners: [[f32; 4]; 4],
    local: [[f32; 4]; 4],
    recorded: [[f32; 4]; 4],
    opacity: [f32; 4],
    adjust: [f32; 4],
    effects: [f32; 4],
    grading: [f32; 4],
    clip: [f32; 4],
    mask: [f32; 4],
    border: [f32; 4],
    shadow: [f32; 4],
    matte: [f32; 4],
    fill: [f32; 4],
    color: [f32; 4],
    log_rows: [[f32; 4]; 3],
    cutout: [f32; 4],
    vector: [f32; 4],
    vector_half: [f32; 4],
    vector_fill: [f32; 4],
    vector_stroke: [f32; 4],
    reveal: [f32; 4],
    cuts: Cuts,
}

/// The shader's `cuts` and `cut_points`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Cuts {
    masks: [[[f32; 4]; 4]; MAX_MASKS],
    points: [[[[f32; 2]; 2]; CORNERS_EACH / 2]; MAX_MASKS],
    bands: [[[u32; 2]; BANDS]; MAX_MASKS],
}

/// The corners each mask has room for: a heart's, more than a path takes.
const CORNERS_EACH: usize = 128;
/// The bands across a mask that know which of its sides are near.
const BANDS: usize = 64;

/// The part of the output a layer shows during a transition: within `radius` output pixels of `centre`, measured
/// both ways (a circle) or only across (a band down the centre), or only beyond it when `outside`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reveal {
    pub centre: [f32; 2],
    pub radius: f32,
    pub band: bool,
    pub outside: bool,
}

/// A shape a layer draws instead of its image, filling the layer's whole quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vector {
    pub kind: model::ShapeKind,
    /// Straight RGBA; transparent for none.
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    /// Output pixels.
    pub stroke_width: f32,
    /// A rounded rectangle's corner radius as a share of half its shorter side.
    pub radius: f32,
}

/// Straight-alpha RGBA image shared between frames without copying.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub data: Arc<Vec<u8>>,
    pub texels: Texels,
}

impl Image {
    /// An image of 8-bit texels.
    pub fn new(width: u32, height: u32, data: Arc<Vec<u8>>) -> Self {
        Self { width, height, data, texels: Texels::Rgba8 }
    }
}

/// How an image stores its RGBA texels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Texels {
    #[default]
    Rgba8,
    /// 16-bit floats, little-endian: HDR footage in an HDR export, which 8 bits would show in bands.
    Rgba16Float,
}

impl Texels {
    pub fn bytes(self) -> usize {
        match self {
            Self::Rgba8 => 4,
            Self::Rgba16Float => 8,
        }
    }

    fn format(self) -> wgpu::TextureFormat {
        match self {
            Self::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
            Self::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
        }
    }
}

#[derive(Clone)]
pub struct Layer {
    pub image: Image,
    /// Output pixel positions of the top-left, top-right, bottom-right, bottom-left corners.
    pub corners: [[f32; 2]; 4],
    /// Clockwise rotation of the image inside the quad (0, 90, 180, 270).
    pub uv_rotation: u32,
    /// Mirrors the rotated image left to right.
    pub mirror: bool,
    /// Where the picture is taken from to stand steady (`crate::stabilize`); its matte and the footage behind the
    /// person go with it.
    pub warp: Option<Warp>,
    pub opacity: f32,
    pub adjust: Adjust,
    pub blur: f32,
    pub clip: Option<[f32; 4]>,
    pub reveal: Option<Reveal>,
    pub transfer: Transfer,
    pub mask: Option<Mask>,
    /// The clip's masks, over the whole layer before the crop.
    pub shape_masks: model::Masks,
    pub matte: Option<Box<Matte>>,
    /// Taken out of the image before anything else is done to it.
    pub key: Option<Key>,
    /// Plugin effects the image goes through first, in order; each must be prepared (`Gpu::prepare_effect`).
    pub effects: Vec<EffectPass>,
    pub color: ClipColor,
    /// A shape drawn in place of `image`, which is then not read.
    pub vector: Option<Vector>,
    /// A 3D scene drawn in place of `image`, which is then not read, over what the frame shows below the layer.
    pub three: Option<Arc<crate::graphics::three::Frame>>,
    /// Colour fields drawn in place of `image`, over what the frame shows below the layer.
    pub fields: Option<Arc<crate::graphics::fields::Frame>>,
    /// The person of the main footage, who stands in that scene or overlaps those fields.
    pub person: Option<Box<Layer>>,
}

impl Layer {
    /// An upright size in the image's own orientation, as its textures keep it.
    fn upright(&self, [x, y]: [u32; 2]) -> (u32, u32) {
        if self.uv_rotation % 180 == 90 { (y.max(1), x.max(1)) } else { (x.max(1), y.max(1)) }
    }

    /// Where in the texture the point (u, v) of a steadied layer is taken from; `None` for a layer shown as recorded.
    fn recorded(&self, at: [f32; 2]) -> Option<[f32; 2]> {
        let [u, v] = self.warp?.recorded(at);
        Some(texture_uv(u, v, self.uv_rotation, self.mirror))
    }

    /// The part of its picture, `size` texels in the image's own orientation, that shows on an output of this size: left,
    /// top, width and height. Its blur reads that much farther.
    fn part_shown(&self, (out_w, out_h): (u32, u32), (w, h): (u32, u32)) -> [u32; 4] {
        let [corner, right, _, down] = self.corners;
        let (across, along) =
            ([right[0] - corner[0], right[1] - corner[1]], [down[0] - corner[0], down[1] - corner[1]]);
        let area = across[0] * along[1] - across[1] * along[0];
        let whole = [0, 0, w, h];
        if !area.is_finite() || area.abs() < 1.0 {
            return whole;
        }
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (x, y) in [(0.0, 0.0), (out_w as f32, 0.0), (0.0, out_h as f32), (out_w as f32, out_h as f32)] {
            let from = [x - corner[0], y - corner[1]];
            let (u, v) =
                ((from[0] * along[1] - from[1] * along[0]) / area, (across[0] * from[1] - across[1] * from[0]) / area);
            let at = texture_uv(u, v, self.uv_rotation, self.mirror);
            for axis in 0..2 {
                (low[axis], high[axis]) = (low[axis].min(at[axis]), high[axis].max(at[axis]));
            }
        }
        // A blur's taps lie up to twice its length away in the picture as shown, and each reads the texels around it.
        let shown = self.texture_size();
        let reach = |side: u32, shown: u32| {
            let each = side as f32 / shown.max(1) as f32;
            2.0 * self.blur * each + 4.0 * each.max(1.0)
        };
        let span = |axis: usize, side: u32, shown: u32| {
            let from = (low[axis] * side as f32 - reach(side, shown)).floor().clamp(0.0, side as f32 - 1.0) as u32;
            let to =
                (high[axis] * side as f32 + reach(side, shown)).ceil().clamp(from as f32 + 1.0, side as f32) as u32;
            (from, to - from)
        };
        let ((left, width), (top, height)) = (span(0, w, shown.0), span(1, h, shown.1));
        [left, top, width, height]
    }

    /// The texels the layer draws from: its image's, or the result of its effects, no larger than it is shown.
    pub fn texture_size(&self) -> (u32, u32) {
        let Some(first) = self.effects.first() else { return (self.image.width, self.image.height) };
        let (grid, shown) = (self.upright(first.grid), self.upright(first.shown));
        (shown.0.min(grid.0), shown.1.min(grid.1))
    }
}

/// What a layer's colour goes through before its adjustments: its log profile's conversion, then the user's LUT
/// mixed over it at a strength from 0 to 1.
#[derive(Clone, Default)]
pub struct ClipColor {
    pub log: Option<Arc<LogConversion>>,
    pub lut: Option<(Arc<Lut3d>, f32)>,
}

/// One plugin effect drawn over a layer's image (`crate::plugin_effects`).
#[derive(Clone)]
pub struct EffectPass {
    pub key: u64,
    /// The layer's upright size in canvas pixels, the same in the preview and the export.
    pub size: [f32; 2],
    /// The upright texels the effects draw, the same for each effect of a layer: `whole_grid`, or fewer in a preview
    /// that cannot keep up.
    pub grid: [u32; 2],
    /// The texels an export draws, and the preview when it draws the frame whole, so a pattern of canvas pixels comes
    /// out alike.
    pub whole_grid: [u32; 2],
    /// The upright pixels the layer takes in the output; a smaller output gets the effects' picture shrunk to it.
    pub shown: [u32; 2],
    /// Seconds since the clip started, on the timeline.
    pub time: f32,
    /// The clip's length on the timeline in seconds.
    pub duration: f32,
    pub seed: u32,
    /// The part of the layer the canvas shows, upright: left, top, width and height, 0..1.
    pub frame: [f32; 4],
    pub params: [f32; 16],
    /// It belongs to a built-in transition, so an HDR export keeps the light of the picture under it.
    pub transition: bool,
}

/// One plugin transition at a moment, over the whole frame.
#[derive(Clone, Debug)]
pub struct LookPass {
    pub key: u64,
    /// The canvas in its own pixels, the same in the preview and the export.
    pub size: [f32; 2],
    /// 0 on the outgoing clip to 1 on the incoming one.
    pub progress: f32,
    /// Seconds since the transition started.
    pub time: f32,
    pub duration: f32,
    pub seed: u32,
    pub params: [f32; 16],
}

/// Why a frame failed on the GPU itself, so what it drew must not be drawn again on this device.
#[derive(Debug)]
pub enum GpuFault {
    Timeout(Duration),
    Lost(String),
    Error(String),
    /// The wait for the frame ended at the caller's cancel.
    Stopped,
}

impl std::fmt::Display for GpuFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(limit) => write!(f, "the GPU took longer than {} s to draw it", limit.as_secs_f32()),
            Self::Lost(why) => write!(f, "the GPU stopped while drawing it ({why})"),
            Self::Error(why) => write!(f, "the GPU refused to draw it ({why})"),
            Self::Stopped => write!(f, "CANCELLED: stopped while the GPU drew the frame"),
        }
    }
}

impl std::error::Error for GpuFault {}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EffectUniform {
    to_texture: [f32; 4],
    to_upright: [f32; 4],
    offsets: [f32; 4],
    /// Upright size in canvas pixels, time, transfer of the image read.
    info: [f32; 4],
    /// The clip's or the transition's length on the timeline in seconds, how far the transition is, and 1 to keep the
    /// light of an HDR picture; the last is unused.
    clip: [f32; 4],
    seed: [u32; 4],
    frame: [f32; 4],
    params: [[f32; 4]; 4],
}

/// The affine map from the layer's upright (u, v) to its texture and back, as columns and offsets.
fn orientation(rotation: u32, mirror: bool) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let o = texture_uv(0.0, 0.0, rotation, mirror);
    let x = texture_uv(1.0, 0.0, rotation, mirror);
    let y = texture_uv(0.0, 1.0, rotation, mirror);
    let (ax, ay) = ([x[0] - o[0], x[1] - o[1]], [y[0] - o[0], y[1] - o[1]]);
    // A rotation with a mirror is orthonormal: its inverse is its transpose.
    let back = [ax[0], ay[0], ax[1], ay[1]];
    let back_offset = [-(ax[0] * o[0] + ax[1] * o[1]), -(ay[0] * o[0] + ay[1] * o[1])];
    ([ax[0], ax[1], ay[0], ay[1]], back, [o[0], o[1], back_offset[0], back_offset[1]])
}

/// The person cut out of a layer by a matte, over a fill.
#[derive(Clone)]
pub struct Matte {
    /// The person in alpha, covering the layer image in its orientation; `None` fills what the layer's own key
    /// left see-through.
    pub alpha: Option<Image>,
    pub fill: Fill,
}

#[derive(Clone)]
pub enum Fill {
    /// The layer's own picture blurred, in the layer image's orientation; graded with the person.
    Footage(Image),
    /// Straight RGBA, shown as picked.
    Color([f32; 4]),
    /// An upright picture shown as picked; `scale` maps the layer's upright (u, v) about the centre into it.
    Picture { image: Image, scale: [f32; 2] },
}

/// The visible part of a layer and how its edge is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    /// Left, top, right and bottom edges of the visible part, in 0..1 of the quad.
    pub rect: [f32; 4],
    /// Share of half the shorter visible side, 0 to 1; it scales with the quad, as in a zoom transition.
    pub radius: f32,
    /// Output pixels, outside the edge.
    pub border: f32,
    /// Straight RGBA.
    pub border_color: [f32; 4],
    /// Opacity of the shadow, 0 for none.
    pub shadow: f32,
    /// Output pixels.
    pub shadow_blur: f32,
}

impl Mask {
    /// How far the border and shadow reach past the visible part, plus a pixel of edge smoothing.
    fn reach(&self) -> f32 {
        let shadow = if self.shadow > 0.0 { self.shadow_blur * SHADOW_OFFSET + self.shadow_blur } else { 0.0 };
        self.border + shadow + 1.0
    }
}

/// The shader's masks of a layer `size` output pixels wide and high. Values out of bounds, as from a project that skipped
/// validation, are brought into them.
fn cuts(masks: &model::Masks, size: [f32; 2]) -> ([f32; 4], Cuts) {
    use model::MaskKind::*;
    let bounded = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
    let (offset, side) = (model::MAX_MASK_OFFSET, model::MAX_MASK_SIZE);
    let mut cuts: Cuts = bytemuck::Zeroable::zeroed();
    let count = masks.len().min(MAX_MASKS);
    for (i, mask) in masks.iter().take(count).enumerate() {
        let kind = match mask.kind {
            Circle => 1.0,
            Rectangle => 2.0,
            Linear => 3.0,
            Mirror => 4.0,
            Path => 5.0,
            Heart | Star => 6.0,
        };
        let mut corners = mask.outline();
        corners.truncate(CORNERS_EACH);
        for (at, corner) in corners.iter_mut().enumerate() {
            *corner = corner.map(|v| bounded(v, 0.0, 1.0));
            cuts.points[i][at / 2][at % 2] = *corner;
        }
        cuts.masks[i] = [
            [
                kind,
                mask.invert as u8 as f32,
                bounded(mask.feather, 0.0, 1.0) * size[0].min(size[1]),
                bounded(mask.rotation, -1e6, 1e6).to_radians(),
            ],
            [
                0.5 + bounded(mask.x, -offset, offset),
                0.5 + bounded(mask.y, -offset, offset),
                bounded(mask.width, 0.0, side) * size[0] / 2.0,
                bounded(mask.height, 0.0, side) * size[1] / 2.0,
            ],
            [!mask.mode.is_add() as u8 as f32, (i * CORNERS_EACH) as f32, corners.len() as f32, (i * BANDS) as f32],
            [0.0; 4],
        ];
        if !corners.is_empty() {
            let [shape, at, ..] = cuts.masks[i];
            (cuts.masks[i][3], cuts.bands[i]) = bands(&corners, at[3].max(1e-3), shape[2].max(1.0), kind > 5.5);
        }
    }
    ([count as f32, size[0], size[1], 0.0], cuts)
}

/// Where the bands across a mask start and how many go into a pixel, and the sides each band is near, bit by bit: those
/// that a point in it could be within half of `fade` of, or level with. `half` is half the mask's height in output
/// pixels, `even` a shape the same on both sides, which needs only the right one.
fn bands(corners: &[[f32; 2]], half: f32, fade: f32, even: bool) -> ([f32; 4], [[u32; 2]; BANDS]) {
    let reach = half + fade;
    let height = 2.0 * reach / BANDS as f32;
    // Beyond what rounding in the shader can move a point by.
    let margin = fade / 2.0 + height * 0.05 + 0.01;
    let mut near = [[0; 2]; BANDS];
    let y = |i: usize| (corners[i % corners.len()][1] * 2.0 - 1.0) * half;
    let sides = if even { corners.len() / 2 } else { corners.len() };
    for side in 0..sides.min(64) {
        let (top, bottom) = (y(side).min(y(side + 1)) - margin, y(side).max(y(side + 1)) + margin);
        for (band, near) in near.iter_mut().enumerate() {
            let start = band as f32 * height - reach;
            if top <= start + height && bottom >= start {
                near[side / 32] |= 1 << (side % 32);
            }
        }
    }
    ([-reach, 1.0 / height, 0.0, 0.0], near)
}

/// How far a shadow falls below the layer, as a share of its blur.
const SHADOW_OFFSET: f32 = 0.4;

/// Where the image point shown at `(u, v)` of the quad lies in the texture, for an image rotated clockwise by
/// `rotation` and then mirrored.
pub(crate) fn texture_uv(u: f32, v: f32, rotation: u32, mirror: bool) -> [f32; 2] {
    let u = if mirror { 1.0 - u } else { u };
    match rotation % 360 {
        90 => [v, 1.0 - u],
        180 => [1.0 - u, 1.0 - v],
        270 => [1.0 - v, u],
        _ => [u, v],
    }
}

// A frame has a few draws, built anew each frame; boxing a transition's pair would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub enum Draw {
    Layer(Layer),
    /// Both layers contribute premultiplied colour to a transparent intermediate.
    Transition([Layer; 2]),
    /// A plugin's transition from the picture of the first side to that of the second, each drawn bottom to top.
    Look {
        sides: [Vec<Layer>; 2],
        pass: LookPass,
    },
    /// An adjustment layer: everything drawn before it, background included, becomes the picture of this layer, whose
    /// own image is not read, and it draws that picture adjusted over it at its opacity.
    Adjustment(Layer),
}

struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_row: u32,
}

struct TransitionTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    transitions: Vec<TransitionTarget>,
    /// The picture below each adjustment layer of a frame.
    adjusted: Vec<wgpu::Texture>,
    layout: wgpu::BindGroupLayout,
    effect_layout: wgpu::BindGroupLayout,
    effect_pipelines: HashMap<u64, wgpu::RenderPipeline>,
    /// The shaders of the effects prepared so far, for a device that takes over in the middle of a frame.
    pub effect_shaders: HashMap<u64, Arc<str>>,
    shrink: wgpu::RenderPipeline,
    /// Draws a layer's chroma key (`crate::key`).
    key: wgpu::RenderPipeline,
    /// The keyed picture of each layer with a key in a frame.
    keyed: Vec<wgpu::Texture>,
    /// The textures of each layer with effects in a frame.
    effect_targets: Vec<EffectTargets>,
    /// The picture of the last plugin transition; only the main track has one, so a frame needs no more.
    look: Option<wgpu::Texture>,
    /// Frames whose wait acts as if the GPU never answered, for tests of a hung driver.
    #[doc(hidden)]
    pub hung_frames: u32,
    /// How many times each frame is drawn, so this GPU takes as long as one that many times slower: `preview_stacks`
    /// and the UI flows measure with it.
    #[doc(hidden)]
    pub repeats: u32,
    /// Draws masks as only the preview may (`NEAR_SIDES`).
    pub quick: bool,
    /// Draws effects where the output does not show them too, for a test that nothing of them is missed.
    #[cfg(test)]
    unseen_too: bool,
    /// A frame came out of this device, so its shaders are built.
    pub drew: bool,
    /// Output x left of which layers draw without their adjustments, for the preview's before and after; 0 for none.
    pub compare: f32,
    /// Errors wgpu reported outside an error scope during the frame, which by default would panic.
    errors: Arc<Mutex<Vec<String>>>,
    lost: Arc<Mutex<Option<String>>>,
    target: Option<Target>,
    /// Textures from the previous frame, keyed by the image allocation they hold.
    textures: HashMap<usize, (Arc<Vec<u8>>, wgpu::Texture)>,
    /// Log curve and LUT textures from the previous frame, keyed by what they hold.
    curves: HashMap<usize, (Arc<LogConversion>, wgpu::Texture)>,
    luts: HashMap<usize, (Arc<Lut3d>, wgpu::Texture)>,
    /// Bound where a layer has no matte or fill.
    blank: wgpu::Texture,
    /// Bound where a layer has no log profile or LUT.
    blank_curve: wgpu::Texture,
    blank_lut: wgpu::Texture,
    pub adapter_name: String,
    /// Draws 3D scenes, made with the first one; an error is a GPU that cannot.
    three: Option<std::result::Result<Box<Three>, String>>,
    crown: Option<crate::graphics::three::crown::Crown>,
    fields: Option<crate::graphics::fields::draw::Fields>,
    /// Frames are HLG BT.2020 in 16-bit floats, for an HDR export, instead of SDR BT.709 in 8 bits.
    hdr: bool,
}

/// Two textures a layer's effects draw into in turn, and the one their picture is shrunk into for a smaller output.
struct EffectTargets {
    passes: [wgpu::Texture; 2],
    shrunk: Option<wgpu::Texture>,
}

/// How often a wait for the GPU looks at its cancel.
const WAIT_SLICE: Duration = Duration::from_millis(25);

/// A pipeline drawing a whole texture through `module`'s `vs` and `fs`, replacing what was there.
fn whole_texture_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    [vs, fs]: [&str; 2],
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(fs),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    texture_entry_of(binding, wgpu::TextureViewDimension::D2)
}

fn texture_entry_of(binding: u32, view_dimension: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension,
            multisampled: false,
        },
        count: None,
    }
}

/// A log curve as a 32-bit float 1D texture.
fn curve_texture(device: &wgpu::Device, queue: &wgpu::Queue, curve: &[f32]) -> wgpu::Texture {
    device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("log curve"),
            size: wgpu::Extent3d { width: curve.len() as u32, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D1,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(curve),
    )
}

/// A LUT as an RGBA 32-bit float 3D texture, red along x.
fn lut_texture(device: &wgpu::Device, queue: &wgpu::Queue, lut: &Lut3d) -> wgpu::Texture {
    let n = lut.size as u32;
    let size = wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n };
    let texels: Vec<f32> = lut.data.iter().flat_map(|&[r, g, b]| [r, g, b, 1.0]).collect();
    device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("lut"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels),
    )
}

/// Logs `line` the first time only, as every preview, export and thumbnail opens the GPU again.
fn log_once(level: log::Level, line: String) {
    static LOGGED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
    if LOGGED.lock().unwrap().insert(line.clone()) {
        log::log!(level, "{line}");
    }
}

/// The backends `WGPU_BACKEND` names, or `every` one when it names none this system has, such as `dx11`.
fn backends(named: Option<&str>, every: wgpu::Backends) -> wgpu::Backends {
    let Some(named) = named else { return every };
    let known = wgpu::Backends::from_comma_list(named) & wgpu::Instance::enabled_backend_features();
    if known.is_empty() {
        log_once(
            log::Level::Warn,
            format!("WGPU_BACKEND={named} names no graphics backend of this system, so it is ignored"),
        );
        return every;
    }
    known
}

/// wgpu's own order for `PowerPreference::HighPerformance`, whose first adapter `request_adapter` returns; adapters
/// of one kind stay in the order wgpu lists them.
fn preference(kind: wgpu::DeviceType) -> u8 {
    match kind {
        wgpu::DeviceType::DiscreteGpu => 1,
        wgpu::DeviceType::IntegratedGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::VirtualGpu => 4,
        wgpu::DeviceType::Cpu => 5,
    }
}

fn gpu_name(info: &wgpu::AdapterInfo) -> String {
    format!("{} ({})", info.name, info.backend)
}

/// How many of the first adapters act as if their device did not open in a debug build, to see the others used:
/// `NUZKY_TEST_REFUSE_GPUS`, or the file it names, so a test can change it while Nuzky runs.
fn refused_adapters() -> usize {
    if !cfg!(debug_assertions) {
        return 0;
    }
    let Ok(asked) = std::env::var("NUZKY_TEST_REFUSE_GPUS") else { return 0 };
    std::fs::read_to_string(&asked).unwrap_or(asked).trim().parse().unwrap_or(0)
}

/// Opens the first of `adapters`, each with its name, that `open` can.
fn open_first<A, T>(adapters: impl Iterator<Item = (String, A)>, open: impl Fn(A) -> Result<T>) -> Result<T> {
    let mut failed = false;
    let refused = refused_adapters();
    for (index, (name, adapter)) in adapters.enumerate() {
        let opened = if index < refused { Err(anyhow!("NUZKY_TEST_REFUSE_GPUS refuses it")) } else { open(adapter) };
        match opened {
            Ok(opened) => {
                if failed {
                    log_once(log::Level::Warn, format!("Drawing on the GPU {name} instead"));
                }
                return Ok(opened);
            }
            Err(e) => log_once(log::Level::Warn, format!("The GPU {name} did not open: {e:#}")),
        }
        failed = true;
    }
    if !failed {
        log_once(log::Level::Warn, "No GPU adapter found".into());
    }
    bail!("Nuzky cannot draw with any graphics driver on this computer. Update the graphics driver.")
}

impl Gpu {
    pub fn new() -> Result<Self> {
        Self::with_range(false)
    }

    /// Draws a little quicker than an export, which differs from it by a level in a few pixels of a mask's edge.
    pub fn for_preview() -> Result<Self> {
        Self::start(false, true)
    }

    /// `hdr` draws frames as HLG BT.2020 and `render` returns them as 16-bit RGBA (`Texels::Rgba16Float` read back
    /// as unsigned 16-bit integers), for an HDR export.
    pub fn with_range(hdr: bool) -> Result<Self> {
        Self::start(hdr, false)
    }

    fn start(hdr: bool, quick: bool) -> Result<Self> {
        // Debug builds name every GPU object by default. Vulkan loaders before 1.4.345 look the device
        // up for each name without the lock that guards another renderer's new instance freeing unused
        // drivers, so preview and export starting together crashed. WGPU_DEBUG=1 still names them.
        let mut options = wgpu::InstanceDescriptor::new_without_display_handle();
        options.flags.remove(wgpu::InstanceFlags::DEBUG);
        let every = options.backends;
        let mut options = options.with_env();
        options.backends = backends(std::env::var("WGPU_BACKEND").ok().as_deref(), every);
        let instance = wgpu::Instance::new(options);
        let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        adapters.sort_by_key(|adapter| preference(adapter.get_info().device_type));
        open_first(adapters.iter().map(|adapter| (gpu_name(&adapter.get_info()), adapter)), |adapter| {
            Self::open(adapter, hdr, quick)
        })
    }

    /// The renderer on `adapter`; fails when its driver opens no device or refuses what every frame needs.
    fn open(adapter: &wgpu::Adapter, hdr: bool, quick: bool) -> Result<Self> {
        let frame_format = if hdr { Texels::Rgba16Float } else { Texels::Rgba8 }.format();
        let info = adapter.get_info();
        let adapter_name = gpu_name(&info);
        // Before the device opens, where a driver can crash, so the log of a Nuzky that ended there names it.
        let driver: Vec<&str> =
            [info.driver.trim(), info.driver_info.trim()].into_iter().filter(|s| !s.is_empty()).collect();
        let driver = if driver.is_empty() { String::new() } else { format!(", driver {}", driver.join(" ")) };
        log_once(log::Level::Info, format!("Opening the GPU {adapter_name}{driver}"));
        let (device, queue) = pollster::block_on(
            // The default limits, lowered to what the GPU has where it has less, as the iOS Simulator's Metal does.
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("nuzky"),
                required_limits: wgpu::Limits::default().or_worse_values_from(&adapter.limits()),
                ..Default::default()
            }),
        )
        .context("Cannot open GPU device")?;
        let errors = Arc::new(Mutex::new(Vec::new()));
        let reported = errors.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            log::error!("GPU error: {error}");
            reported.lock().unwrap().push(error.to_string());
        }));
        let lost = Arc::new(Mutex::new(None));
        let gone = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                log::error!("The GPU device was lost: {message}");
            }
            *gone.lock().unwrap() = Some(format!("{reason:?}: {message}"));
        });

        let sides = if quick { NEAR_SIDES } else { EVERY_SIDE };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compositor"),
            source: wgpu::ShaderSource::Wgsl(
                format!("const MAX_MASKS = {MAX_MASKS};\nconst CORNERS_EACH = {CORNERS_EACH};\nconst BANDS = {BANDS};\n{SHADER}{sides}{HDR_WGSL}")
                    .into(),
            ),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
                texture_entry_of(4, wgpu::TextureViewDimension::D1),
                texture_entry_of(5, wgpu::TextureViewDimension::D3),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("compositor"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("compositor"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: frame_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let component = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let additive = make_pipeline(wgpu::BlendState { color: component, alpha: component });
        let effect_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
            ],
        });
        let shrink_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shrink"),
            source: wgpu::ShaderSource::Wgsl(SHRINK.into()),
        });
        let shrink = whole_texture_pipeline(&device, &effect_layout, &shrink_module, ["vs", "fs"], frame_format);
        let key_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("key"),
            source: wgpu::ShaderSource::Wgsl(format!("{KEY_WGSL}{HDR_WGSL}").into()),
        });
        let key = whole_texture_pipeline(&device, &effect_layout, &key_module, ["vs", "fs"], frame_format);
        let blank = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("blank"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0, 0, 0, 0],
        );
        let blank_curve = curve_texture(&device, &queue, &[0.0; 2]);
        let blank_lut = lut_texture(&device, &queue, &Lut3d { size: 2, data: vec![[0.0; 3]; 8] });
        let refused = std::mem::take(&mut *errors.lock().unwrap());
        if let Some(why) = lost.lock().unwrap().clone().or_else(|| refused.into_iter().next()) {
            bail!("The GPU cannot draw frames: {why}");
        }
        Ok(Self {
            device,
            queue,
            pipeline,
            additive,
            transitions: Vec::new(),
            look: None,
            adjusted: Vec::new(),
            layout,
            effect_layout,
            effect_pipelines: HashMap::new(),
            effect_shaders: HashMap::new(),
            shrink,
            key,
            keyed: Vec::new(),
            effect_targets: Vec::new(),
            hung_frames: 0,
            repeats: 1,
            quick,
            #[cfg(test)]
            unseen_too: false,
            drew: false,
            compare: 0.0,
            errors,
            lost,
            target: None,
            textures: HashMap::new(),
            curves: HashMap::new(),
            luts: HashMap::new(),
            blank,
            blank_curve,
            blank_lut,
            adapter_name,
            three: None,
            fields: None,
            crown: None,
            hdr,
        })
    }

    pub fn is_hdr(&self) -> bool {
        self.hdr
    }

    fn frame_format(&self) -> wgpu::TextureFormat {
        if self.hdr { Texels::Rgba16Float } else { Texels::Rgba8 }.format()
    }

    /// Bytes of a frame's texel as the GPU draws it.
    fn frame_texel_bytes(&self) -> u32 {
        if self.hdr { 8 } else { 4 }
    }

    /// An SDR colour, straight, in the frames' colour.
    fn output_color([r, g, b, a]: [f32; 4], hdr: bool) -> [f32; 4] {
        if !hdr {
            return [r, g, b, a];
        }
        let [r, g, b] = sdr_to_hlg([r, g, b]);
        [r, g, b, a]
    }

    pub fn max_texture_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    fn target(&mut self, w: u32, h: u32) -> &Target {
        if self.target.as_ref().map(|t| t.size) != Some((w, h)) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("frame"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.frame_format(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let padded_row = (w * self.frame_texel_bytes()).div_ceil(256) * 256;
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: padded_row as u64 * h as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.target = Some(Target { size: (w, h), texture, view, readback, padded_row });
        }
        self.target.as_ref().unwrap()
    }

    fn texture_for(&mut self, image: &Image) -> Result<wgpu::Texture> {
        let key = Arc::as_ptr(&image.data) as usize;
        if let Some((_, tex)) = self.textures.get(&key) {
            return Ok(tex.clone());
        }
        // wgpu panics on invalid textures; callers size layers to the limit, so this is a bug guard.
        let max = self.max_texture_dimension();
        if image.width == 0
            || image.height == 0
            || image.width.max(image.height) > max
            || image.data.len() < image.width as usize * image.height as usize * image.texels.bytes()
        {
            bail!("Cannot draw a {}×{} layer (GPU limit {max} px)", image.width, image.height);
        }
        let size = wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("layer"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: image.texels.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * image.texels.bytes() as u32),
                rows_per_image: None,
            },
            size,
        );
        self.textures.insert(key, (image.data.clone(), tex.clone()));
        Ok(tex)
    }

    /// `textures` are the layer's image, its matte and its fill, then its log profile's LUT and its own LUT.
    fn bind(&self, layer: &Layer, textures: [&wgpu::Texture; 5], w: u32, h: u32, premult: bool) -> wgpu::BindGroup {
        let base = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let shift = (layer.uv_rotation / 90) as usize % 4;
        let mut corners = [[0.0; 4]; 4];
        let mut local = [[0.0; 4]; 4];
        let mut recorded = [[0.0; 4]; 4];
        // Effects drew the picture steady already.
        let steady = layer.effects.is_empty();
        let clip_space = |p: [f32; 2]| [p[0] / w as f32 * 2.0 - 1.0, 1.0 - p[1] / h as f32 * 2.0];
        // Triangle strip order: top-left, top-right, bottom-left, bottom-right.
        let strip = [0usize, 1, 3, 2];
        // The quad is a parallelogram: a point at (u, v) of it is the top-left corner plus u of the top edge and v of
        // the left one.
        let [tl, tr, _, bl] = layer.corners;
        let across = [tr[0] - tl[0], tr[1] - tl[1]];
        let down = [bl[0] - tl[0], bl[1] - tl[1]];
        let size = [across[0].hypot(across[1]).max(1e-3), down[0].hypot(down[1]).max(1e-3)];
        let (mask, border, shadow) = match layer.mask {
            None => {
                for (slot, cyclic) in strip.into_iter().enumerate() {
                    let p = clip_space(layer.corners[cyclic]);
                    // Mirrored, each corner shows what its left-right partner would.
                    let source = if layer.mirror { [1, 0, 3, 2][cyclic] } else { cyclic };
                    let plain = base[(source + 4 - shift) % 4];
                    let taken = layer.recorded(base[cyclic]).unwrap_or(plain);
                    let uv = if steady { taken } else { plain };
                    recorded[slot] = [taken[0], taken[1], 0.0, 0.0];
                    corners[slot] = [p[0], p[1], uv[0], uv[1]];
                    local[slot] = [0.0, 0.0, base[cyclic][0], base[cyclic][1]];
                }
                ([0.0; 4], [0.0; 4], [0.0; 4])
            }
            Some(mask) => {
                // The drawn quad is the visible part plus the reach of the border and shadow.
                let [left, top, right, bottom] = mask.rect;
                let centre = [(left + right) / 2.0, (top + bottom) / 2.0];
                let reach = [mask.reach() / size[0], mask.reach() / size[1]];
                let drawn = [
                    [left - reach[0], top - reach[1]],
                    [right + reach[0], top - reach[1]],
                    [right + reach[0], bottom + reach[1]],
                    [left - reach[0], bottom + reach[1]],
                ];
                for (slot, cyclic) in strip.into_iter().enumerate() {
                    let [u, v] = drawn[cyclic];
                    let p = clip_space([tl[0] + u * across[0] + v * down[0], tl[1] + u * across[1] + v * down[1]]);
                    let plain = texture_uv(u, v, layer.uv_rotation, layer.mirror);
                    let taken = layer.recorded([u, v]).unwrap_or(plain);
                    let uv = if steady { taken } else { plain };
                    recorded[slot] = [taken[0], taken[1], 0.0, 0.0];
                    corners[slot] = [p[0], p[1], uv[0], uv[1]];
                    local[slot] = [(u - centre[0]) * size[0], (v - centre[1]) * size[1], u, v];
                }
                // min and max rather than clamp, which panics on the NaN of a broken project.
                let half = [((right - left) * size[0] / 2.0).max(1e-3), ((bottom - top) * size[1] / 2.0).max(1e-3)];
                let [r, g, b, a] = Self::output_color(mask.border_color, self.hdr);
                (
                    [half[0], half[1], mask.radius.clamp(0.0, 1.0) * half[0].min(half[1]), mask.border],
                    [r * a, g * a, b * a, a],
                    [mask.shadow, mask.shadow_blur.max(1e-3), mask.shadow_blur * SHADOW_OFFSET, 0.0],
                )
            }
        };
        // Effects draw SDR, so the picture is not tone mapped again; HDR footage behind it is, on its own. A built-in
        // transition's effect in an HDR export leaves the picture encoded as it was.
        let transfer = self.transfer(layer) as u8 as f32;
        let (picture_transfer, footage_transfer) =
            if layer.effects.is_empty() || self.keeps_light(layer) { (transfer, 0.0) } else { (0.0, transfer) };
        let (mut matte, fill) = match layer.matte.as_ref().map(|m| &m.fill) {
            None => ([0.0; 4], [0.0; 4]),
            Some(Fill::Footage(_)) => ([1.0, footage_transfer, 0.0, 0.0], [0.0; 4]),
            Some(Fill::Color(color)) => {
                let [r, g, b, a] = Self::output_color(*color, self.hdr);
                ([2.0, 0.0, 0.0, 0.0], [r * a, g * a, b * a, a])
            }
            Some(Fill::Picture { scale, .. }) => ([3.0, scale[0], scale[1], 0.0], [0.0; 4]),
        };
        matte[3] = match &layer.matte {
            Some(m) if m.alpha.is_none() => 1.0,
            Some(_) if layer.key.is_some() => 2.0,
            _ => 0.0,
        };
        let (cutout, cuts) = cuts(&layer.shape_masks, size);
        let premultiplied = |[r, g, b, a]: [f32; 4]| [r * a, g * a, b * a, a];
        let [vector, vector_half, vector_fill, vector_stroke] = layer.vector.map_or([[0.0; 4]; 4], |v| {
            let kind = match v.kind {
                model::ShapeKind::Rectangle => 1.0,
                model::ShapeKind::RoundedRectangle => 2.0,
                model::ShapeKind::Ellipse => 3.0,
                model::ShapeKind::Arrow => 4.0,
                model::ShapeKind::Line => 5.0,
            };
            let (head, spread) = model::ShapeStyle::arrow_head(size[0], v.stroke_width);
            [
                [kind, v.stroke_width, v.radius, 0.0],
                [size[0] / 2.0, size[1] / 2.0, head, spread],
                premultiplied(v.fill),
                premultiplied(v.stroke),
            ]
        });
        let a = layer.adjust;
        let uniform = LayerUniform {
            corners,
            local,
            recorded,
            opacity: [layer.opacity.clamp(0.0, 1.0), picture_transfer, self.compare, self.hdr as u8 as f32],
            adjust: [a.brightness, a.contrast, a.saturation, a.temperature],
            effects: [a.vignette, layer.blur, premult as u8 as f32, a.fade],
            grading: [a.exposure, a.tint, a.highlights, a.shadows],
            clip: layer.clip.unwrap_or([0.0, 0.0, w as f32, h as f32]),
            mask,
            border,
            shadow,
            matte,
            fill,
            color: [
                layer.color.log.is_some() as u8 as f32,
                layer.color.lut.as_ref().map_or(0.0, |(_, strength)| strength.clamp(0.0, 1.0)),
                layer.color.lut.is_some() as u8 as f32,
                0.0,
            ],
            log_rows: layer.color.log.as_ref().map_or([[0.0; 4]; 3], |log| log.to_2020.map(|[a, b, c]| [a, b, c, 0.0])),
            cutout,
            vector,
            vector_half,
            vector_fill,
            vector_stroke,
            reveal: layer.reveal.map_or([0.0; 4], |r| {
                [r.centre[0], r.centre[1], r.radius, [[1.0, 2.0], [3.0, 4.0]][r.band as usize][r.outside as usize]]
            }),
            cuts,
        };
        let buffer = self.uniform_buffer("layer", bytemuck::bytes_of(&uniform));
        self.bind_group(&buffer, textures.map(|t| t.create_view(&Default::default())))
    }

    /// Written through the queue: a buffer mapped at creation panics in wgpu on a lost device.
    fn uniform_buffer(&self, label: &str, contents: &[u8]) -> wgpu::Buffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: contents.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, contents);
        buffer
    }

    fn bind_group(&self, buffer: &wgpu::Buffer, views: [wgpu::TextureView; 5]) -> wgpu::BindGroup {
        let [image, matte, fill, log, file] = views.each_ref().map(wgpu::BindingResource::TextureView);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layer"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: image },
                wgpu::BindGroupEntry { binding: 2, resource: matte },
                wgpu::BindGroupEntry { binding: 3, resource: fill },
                wgpu::BindGroupEntry { binding: 4, resource: log },
                wgpu::BindGroupEntry { binding: 5, resource: file },
            ],
        })
    }

    fn curve_texture_for(&mut self, log: &Arc<LogConversion>) -> wgpu::Texture {
        let key = Arc::as_ptr(log) as usize;
        let (device, queue) = (&self.device, &self.queue);
        self.curves.entry(key).or_insert_with(|| (log.clone(), curve_texture(device, queue, &log.curve))).1.clone()
    }

    fn lut_texture_for(&mut self, lut: &Arc<Lut3d>) -> wgpu::Texture {
        let key = Arc::as_ptr(lut) as usize;
        let (device, queue) = (&self.device, &self.queue);
        self.luts.entry(key).or_insert_with(|| (lut.clone(), lut_texture(device, queue, lut))).1.clone()
    }

    /// The textures a layer draws from, keeping each one's image for the next frame. Its effects draw into the
    /// next pair of effect textures, whose last one it then draws from; `output` is the size of what it draws into.
    #[allow(clippy::too_many_arguments)]
    fn layer_textures(
        &mut self,
        layer: &Layer,
        picture: Option<&wgpu::Texture>,
        used: &mut Vec<usize>,
        encoder: &mut wgpu::CommandEncoder,
        effect_slots: &mut usize,
        key_slots: &mut usize,
        output: (u32, u32),
    ) -> Result<[wgpu::Texture; 5]> {
        let mut images = [picture.is_none().then_some(&layer.image), None, None];
        if let Some(matte) = &layer.matte {
            images[1] = matte.alpha.as_ref();
            images[2] = match &matte.fill {
                Fill::Footage(image) | Fill::Picture { image, .. } => Some(image),
                Fill::Color(_) => None,
            };
        }
        let mut textures = [picture.unwrap_or(&self.blank).clone(), self.blank.clone(), self.blank.clone()];
        for (texture, image) in textures.iter_mut().zip(images) {
            if let Some(image) = image {
                *texture = self.texture_for(image)?;
                used.push(Arc::as_ptr(&image.data) as usize);
            }
        }
        if let Some(key) = &layer.key {
            textures[0] = self.draw_key(encoder, key, layer.transfer, &textures[0], *key_slots);
            *key_slots += 1;
        }
        if !layer.effects.is_empty() {
            textures[0] = self.draw_effects(encoder, layer, textures[0].clone(), *effect_slots, output)?;
            *effect_slots += 1;
        }
        let log = match &layer.color.log {
            Some(log) => {
                used.push(Arc::as_ptr(log) as usize);
                self.curve_texture_for(log)
            }
            None => self.blank_curve.clone(),
        };
        let lut = match &layer.color.lut {
            Some((lut, _)) => {
                used.push(Arc::as_ptr(lut) as usize);
                self.lut_texture_for(lut)
            }
            None => self.blank_lut.clone(),
        };
        let [image, matte, fill] = textures;
        Ok([image, matte, fill, log, lut])
    }

    /// How the picture the layer draws from encodes light: a key draws HDR footage as the frame does.
    fn transfer(&self, layer: &Layer) -> Transfer {
        match layer.transfer {
            Transfer::Sdr => Transfer::Sdr,
            transfer if layer.key.is_none() => transfer,
            _ if self.hdr => Transfer::Hlg,
            _ => Transfer::Sdr,
        }
    }

    /// Whether all that the layer's picture goes through is a built-in transition's effect in an HDR export. An effect
    /// of the clip's own makes the picture SDR first.
    fn keeps_light(&self, layer: &Layer) -> bool {
        self.hdr && self.transfer(layer) != Transfer::Sdr && layer.effects.iter().all(|effect| effect.transition)
    }

    /// Draws `image` without the screen of `key`, straight alpha, and returns the texture the layer then draws from.
    fn draw_key(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        key: &Key,
        transfer: Transfer,
        image: &wgpu::Texture,
        slot: usize,
    ) -> wgpu::Texture {
        let (width, height) = (image.width(), image.height());
        if self.keyed.get(slot).is_none_or(|t| (t.width(), t.height()) != (width, height)) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("key"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.frame_format(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            if slot == self.keyed.len() {
                self.keyed.push(texture);
            } else {
                self.keyed[slot] = texture;
            }
        }
        let target = self.keyed[slot].clone();
        let uniform = key.uniform(transfer as u8 as f32, self.hdr);
        self.whole_texture_pass(encoder, &self.key, bytemuck::bytes_of(&uniform), image, &target, (width, height));
        target
    }

    /// Compiles an effect's shader once per device. A shader the GPU refuses fails here, inside error scopes, so
    /// wgpu never panics on it.
    /// Effects draw in the frames' own format, so an HDR export can keep the light of a transition.
    pub fn prepare_effect(&mut self, key: u64, shader: &str) -> std::result::Result<(), String> {
        if self.effect_pipelines.contains_key(&key) {
            return Ok(());
        }
        let internal = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effect"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });
        let entries = ["nuzky_vs", "nuzky_fs"];
        let pipeline = whole_texture_pipeline(&self.device, &self.effect_layout, &module, entries, self.frame_format());
        let errors = [validation.pop(), memory.pop(), internal.pop()].map(pollster::block_on);
        if let Some(error) = errors.into_iter().flatten().next() {
            return Err(format!("the GPU cannot build it: {error}"));
        }
        self.effect_pipelines.insert(key, pipeline);
        self.effect_shaders.entry(key).or_insert_with(|| shader.into());
        Ok(())
    }

    /// Makes what a 3D scene is drawn with, once per device, and the code of its own materials. The error is the GPU's.
    pub fn prepare_three(&mut self, frame: &crate::graphics::three::Frame) -> std::result::Result<(), String> {
        let three = self.three.get_or_insert_with(|| Three::new(&self.device, &self.queue).map(Box::new));
        three.as_mut().map_err(|why| why.clone())?.prepare(&self.device, &frame.shaders)
    }

    /// Draws the layer's 3D scene over `below`, the frame so far, and returns its picture.
    #[allow(clippy::too_many_arguments)]
    fn draw_three(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        frame: &crate::graphics::three::Frame,
        below: Option<&wgpu::Texture>,
        person: Option<&wgpu::Texture>,
        w: u32,
        h: u32,
        slot: usize,
    ) -> Result<wgpu::Texture> {
        self.prepare_three(frame).map_err(anyhow::Error::msg)?;
        let max = self.max_texture_dimension() as f32;
        let [corner, right, _, down] = layer.corners;
        let along = |to: [f32; 2]| [to[0] - corner[0], to[1] - corner[1]];
        let side = |[x, y]: [f32; 2]| x.hypot(y).round().clamp(1.0, max.min(8192.0)) as u32;
        let share = |[x, y]: [f32; 2]| [x / w as f32, y / h as f32];
        let canvas = Canvas {
            device: &self.device,
            queue: &self.queue,
            below,
            hlg: self.hdr,
            person,
            place: Place { corner: share(corner), right: share(along(right)), down: share(along(down)) },
            size: (side(along(right)), side(along(down))),
            slot,
        };
        let Some(Ok(three)) = &mut self.three else { anyhow::bail!("A 3D scene was drawn before it was prepared") };
        Ok(three.draw(encoder, &canvas, frame))
    }

    /// `cut`, the picture of the person `layer`, with their head rounded when the footage ends in it within `rows`.
    fn crowned(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        cut: wgpu::Texture,
        index: &mut usize,
        rows: std::ops::Range<f32>,
    ) -> wgpu::Texture {
        let [corner, right, _, down] = layer.corners;
        let level = (corner[1] - right[1]).abs() < 0.5 && corner[1] < down[1];
        if !level || !rows.contains(&corner[1]) {
            return cut;
        }
        let whole = self.adjusted_target(*index, cut.width(), cut.height());
        *index += 1;
        let format = self.frame_format();
        let crown = self.crown.get_or_insert_with(|| crate::graphics::three::crown::Crown::new(&self.device, format));
        crown.draw((&self.device, &self.queue), encoder, &cut, &whole, corner[1]);
        whole
    }

    /// Draws colour fields, the video among them, into `to`.
    fn draw_fields(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &crate::graphics::fields::Frame,
        below: &wgpu::Texture,
        person: Option<&wgpu::Texture>,
        to: &wgpu::Texture,
        used: &mut Vec<usize>,
    ) -> Result<()> {
        let mut texture = |image: Option<&Image>| {
            image
                .map(|image| {
                    used.push(Arc::as_ptr(&image.data) as usize);
                    self.texture_for(image)
                })
                .transpose()
        };
        let over = texture(frame.over.as_ref().map(|o| &o.0))?;
        let ink = texture(frame.ink.as_ref().map(|o| &o.0))?;
        let ground = texture(frame.ground.as_ref())?;
        let format = self.frame_format();
        let fields = self
            .fields
            .get_or_insert_with(|| crate::graphics::fields::draw::Fields::new(&self.device, format, HDR_WGSL));
        let from = crate::graphics::fields::draw::Inputs {
            below,
            person,
            over: over.as_ref(),
            ink: ink.as_ref(),
            ground: ground.as_ref(),
            blank: &self.blank,
        };
        fields.draw((&self.device, &self.queue), encoder, frame, &from, to, self.hdr);
        Ok(())
    }

    /// Draws the layer's effects over `image` on their own grid, then shrinks the result to the size the layer is
    /// shown at when that is smaller, and returns the texture the layer then draws from.
    fn draw_effects(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        image: wgpu::Texture,
        slot: usize,
        output: (u32, u32),
    ) -> Result<wgpu::Texture> {
        let (w, h) = layer.upright(layer.effects[0].grid);
        let shown = layer.texture_size();
        let shrunk = (shown != (w, h)).then_some(shown);
        let format = self.frame_format();
        let make = |(width, height): (u32, u32)| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("effect"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let size = |texture: &wgpu::Texture| (texture.width(), texture.height());
        let targets = match self.effect_targets.get(slot) {
            Some(targets) if size(&targets.passes[0]) == (w, h) => EffectTargets {
                passes: targets.passes.clone(),
                shrunk: targets.shrunk.clone().filter(|t| Some(size(t)) == shrunk).or_else(|| shrunk.map(make)),
            },
            _ => EffectTargets { passes: [make((w, h)), make((w, h))], shrunk: shrunk.map(make) },
        };
        if slot == self.effect_targets.len() {
            self.effect_targets.push(targets);
        } else {
            self.effect_targets[slot] = targets;
        }
        for effect in &layer.effects {
            if let Some(shader) = self.effect_shaders.get(&effect.key).cloned() {
                self.prepare_effect(effect.key, &shader).map_err(anyhow::Error::msg)?;
            }
        }
        let EffectTargets { passes, shrunk } = &self.effect_targets[slot];
        let (passes, shrunk) = (passes.clone(), shrunk.clone());
        let (to_texture, to_upright, offsets) = orientation(layer.uv_rotation, layer.mirror);
        let mut source = image;
        let mut transfer = self.transfer(layer) as u8 as f32;
        let keep = self.keeps_light(layer) as u8 as f32;
        for (i, effect) in layer.effects.iter().enumerate() {
            let pipeline =
                self.effect_pipelines.get(&effect.key).context("An effect was drawn before it was prepared")?;
            let p = effect.params;
            // The first effect takes the picture steady, so the others and the layer find it so.
            let (to_texture, offsets) = match (i, layer.warp) {
                (0, Some(warp)) => {
                    let at = |u: f32, v: f32| {
                        let [u, v] = warp.recorded([u, v]);
                        texture_uv(u, v, layer.uv_rotation, layer.mirror)
                    };
                    let (o, x, y) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
                    ([x[0] - o[0], x[1] - o[1], y[0] - o[0], y[1] - o[1]], [o[0], o[1], offsets[2], offsets[3]])
                }
                _ => (to_texture, offsets),
            };
            let uniform = EffectUniform {
                to_texture,
                to_upright,
                offsets,
                info: [effect.size[0], effect.size[1], effect.time, transfer],
                clip: [effect.duration, 0.0, keep, 0.0],
                seed: [effect.seed, 0, 0, 0],
                frame: effect.frame,
                params: std::array::from_fn(|row| std::array::from_fn(|column| p[row * 4 + column])),
            };
            let target = &passes[i % 2];
            // What the output leaves out is not drawn, but an effect may read it from the one before.
            let part = if i + 1 == layer.effects.len() { layer.part_shown(output, (w, h)) } else { [0, 0, w, h] };
            self.part_pass(
                encoder,
                pipeline,
                bytemuck::bytes_of(&uniform),
                [&source, &self.blank],
                target,
                (w, h),
                part,
            );
            source = target.clone();
            transfer = 0.0;
        }
        let Some(shrunk) = shrunk else { return Ok(source) };
        // Steps before the last draw into the top-left of the pass texture the effects no longer need, in turn.
        let mut spare = passes[layer.effects.len() % 2].clone();
        let mut from = (w, h);
        loop {
            let to = (shrink_step(from.0, shown.0), shrink_step(from.1, shown.1));
            let target = if to == shown { &shrunk } else { &spare };
            let uniform: [f32; 4] =
                [from.0 as f32 / to.0 as f32, from.1 as f32 / to.1 as f32, from.0 as f32, from.1 as f32];
            let part = if to == shown { layer.part_shown(output, to) } else { [0, 0, to.0, to.1] };
            let inputs = [&source, &self.blank];
            self.part_pass(encoder, &self.shrink, bytemuck::bytes_of(&uniform), inputs, target, to, part);
            if to == shown {
                return Ok(shrunk);
            }
            (source, spare) = (spare, source);
            from = to;
        }
    }

    /// Draws a plugin's transition between two pictures of the whole frame and returns its picture.
    fn draw_look(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        pass: &LookPass,
        sides: [&wgpu::Texture; 2],
        (w, h): (u32, u32),
    ) -> Result<wgpu::Texture> {
        if let Some(shader) = self.effect_shaders.get(&pass.key).cloned() {
            self.prepare_effect(pass.key, &shader).map_err(anyhow::Error::msg)?;
        }
        let target = match self.look.take().filter(|t| (t.width(), t.height()) == (w, h)) {
            Some(target) => target,
            None => self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("look"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.frame_format(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }),
        };
        let pipeline = self.effect_pipelines.get(&pass.key).context("A transition was drawn before it was prepared")?;
        let transfer = if self.hdr { Transfer::Hlg } else { Transfer::Sdr };
        let p = pass.params;
        let uniform = EffectUniform {
            to_texture: [1.0, 0.0, 0.0, 1.0],
            to_upright: [1.0, 0.0, 0.0, 1.0],
            offsets: [0.0; 4],
            info: [pass.size[0], pass.size[1], pass.time, transfer as u8 as f32],
            clip: [pass.duration, pass.progress, 0.0, 0.0],
            seed: [pass.seed, 0, 0, 0],
            frame: [0.0, 0.0, 1.0, 1.0],
            params: std::array::from_fn(|row| std::array::from_fn(|column| p[row * 4 + column])),
        };
        self.two_texture_pass(encoder, pipeline, bytemuck::bytes_of(&uniform), sides, &target, (w, h));
        self.look = Some(target.clone());
        Ok(target)
    }

    /// Draws the top-left `width` × `height` of `target` with `pipeline` from `input` and a uniform of `contents`,
    /// clearing the rest.
    fn whole_texture_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        contents: &[u8],
        input: &wgpu::Texture,
        target: &wgpu::Texture,
        size: (u32, u32),
    ) {
        self.two_texture_pass(encoder, pipeline, contents, [input, &self.blank], target, size);
    }

    fn two_texture_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        contents: &[u8],
        inputs: [&wgpu::Texture; 2],
        target: &wgpu::Texture,
        (width, height): (u32, u32),
    ) {
        self.part_pass(encoder, pipeline, contents, inputs, target, (width, height), [0, 0, width, height]);
    }

    /// `two_texture_pass` that draws only the `part` of it: left, top, width and height.
    #[allow(clippy::too_many_arguments)]
    fn part_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        contents: &[u8],
        inputs: [&wgpu::Texture; 2],
        target: &wgpu::Texture,
        (width, height): (u32, u32),
        [left, top, across, down]: [u32; 4],
    ) {
        #[cfg(test)]
        let [left, top, across, down] = if self.unseen_too { [0, 0, width, height] } else { [left, top, across, down] };
        let buffer = self.uniform_buffer("effect", contents);
        let [input, next] = inputs.map(|input| input.create_view(&Default::default()));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effect"),
            layout: &self.effect_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&input) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&next) },
            ],
        });
        let view = target.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("effect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        pass.set_scissor_rect(left, top, across, down);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..4, 0..1);
    }

    /// The texture the picture below the frame's adjustment layer number `index` is drawn into.
    fn adjusted_target(&mut self, index: usize, w: u32, h: u32) -> wgpu::Texture {
        if self.adjusted.get(index).is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("adjusted"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.frame_format(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            if index == self.adjusted.len() {
                self.adjusted.push(texture);
            } else {
                self.adjusted[index] = texture;
            }
        }
        self.adjusted[index].clone()
    }

    /// Ends the device as a crashed driver would, for tests of what happens then.
    #[doc(hidden)]
    pub fn lose_device(&self) {
        self.device.destroy();
    }

    fn draw_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        background: [f32; 4],
        groups: &[wgpu::BindGroup],
        additive: bool,
    ) {
        let [r, g, b, a] = background;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: a as f64 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if additive { &self.additive } else { &self.pipeline });
        for bg in groups {
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// Composites the layers bottom to top over `background` and returns tight RGBA rows.
    pub fn render(&mut self, w: u32, h: u32, background: [f32; 4], layers: &[Draw]) -> Result<Vec<u8>> {
        self.render_within(w, h, background, layers, None, &AtomicBool::new(false))
    }

    /// `render` that fails with a `GpuFault` when the GPU takes longer than `limit`, or when `stop` is set while it
    /// draws; the device is then still busy with the frame and must not draw again.
    pub fn render_within(
        &mut self,
        w: u32,
        h: u32,
        background: [f32; 4],
        layers: &[Draw],
        limit: Option<Duration>,
        stop: &AtomicBool,
    ) -> Result<Vec<u8>> {
        let max = self.max_texture_dimension();
        if w > max || h > max {
            bail!("This resolution is larger than your GPU supports (max {max} px)");
        }
        let Some(_drawing) = crate::hold::drawing(stop) else { return Err(GpuFault::Stopped.into()) };
        let hung = self.hung_frames > 0;
        self.hung_frames = self.hung_frames.saturating_sub(1);
        for _ in 1..self.repeats {
            let (encoder, _) = self.encode(w, h, background, layers)?;
            self.queue.submit(Some(encoder.finish()));
        }
        let (mut encoder, own_shaders) = self.encode(w, h, background, layers)?;
        let target = self.target.as_ref().expect("encoding a frame makes its target");
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = target.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).ok();
        });
        wait(&self.device, hung, limit, stop)?;
        if let Some(why) = self.lost.lock().unwrap().clone() {
            return Err(GpuFault::Lost(why).into());
        }
        let errors = std::mem::take(&mut *self.errors.lock().unwrap());
        if !errors.is_empty() {
            return Err(GpuFault::Error(errors.join("; ")).into());
        }
        let mapped = rx.recv_timeout(limit.unwrap_or(Duration::from_secs(60)));
        let mapped = mapped.map_err(|_| GpuFault::Lost("no answer from the GPU".into()))?;
        if mapped.is_err() && own_shaders {
            return Err(GpuFault::Lost("the frame could not be read back".into()).into());
        }
        mapped.context("Mapping readback buffer failed")?;
        let row = (w * self.frame_texel_bytes()) as usize;
        let mut out = Vec::with_capacity(row * h as usize);
        {
            let data = slice.get_mapped_range().context("Reading back the frame failed")?;
            for y in 0..h as usize {
                let start = y * target.padded_row as usize;
                out.extend_from_slice(&data[start..start + row]);
            }
        }
        target.readback.unmap();
        self.drew = true;
        if self.hdr {
            half_to_u16(&mut out);
        }
        Ok(out)
    }

    /// The commands that draw the frame into `target`, and whether they run the shaders of plugins.
    fn encode(
        &mut self,
        w: u32,
        h: u32,
        background: [f32; 4],
        layers: &[Draw],
    ) -> Result<(wgpu::CommandEncoder, bool)> {
        let background = Self::output_color(background, self.hdr);
        let mut used = Vec::new();
        let mut bind_groups = Vec::new();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut transition_index = 0;
        let mut adjusted_index = 0;
        let mut effect_slots = 0;
        let mut key_slots = 0;
        let mut three_slots = 0;
        let mut looks = false;
        for draw in layers {
            // A 3D scene mirrors and bends the frame below it, so that is drawn first.
            let scenes = match draw {
                Draw::Layer(layer) => std::slice::from_ref(layer),
                Draw::Transition(pair) => &pair[..],
                Draw::Adjustment(_) | Draw::Look { .. } => &[],
            };
            let mut drawn = [None, None];
            if scenes.iter().any(|layer| layer.three.is_some() || layer.fields.is_some()) {
                let below = self.adjusted_target(adjusted_index, w, h);
                adjusted_index += 1;
                let view = below.create_view(&Default::default());
                self.draw_pass(&mut encoder, &view, background, &bind_groups, false);
                bind_groups.clear();
                let blank = Image::new(1, 1, Arc::new(vec![0; 4]));
                let transfer = if self.hdr { Transfer::Hlg } else { Transfer::Sdr };
                let plain = Layer { transfer, ..crate::render::solid(&blank, w, h) };
                let textures =
                    self.layer_textures(&plain, Some(&below), &mut used, &mut encoder, &mut 0, &mut 0, (w, h))?;
                bind_groups.push(self.bind(&plain, textures.each_ref(), w, h, true));
                for (layer, drawn) in scenes.iter().zip(&mut drawn) {
                    if let Some(frame) = &layer.fields {
                        let person = match layer.person.as_deref() {
                            Some(person) => {
                                let textures = self.layer_textures(
                                    person,
                                    None,
                                    &mut used,
                                    &mut encoder,
                                    &mut effect_slots,
                                    &mut key_slots,
                                    (w, h),
                                )?;
                                let group = self.bind(person, textures.each_ref(), w, h, false);
                                let cut = self.adjusted_target(adjusted_index, w, h);
                                adjusted_index += 1;
                                let view = cut.create_view(&Default::default());
                                self.draw_pass(&mut encoder, &view, [0.0; 4], &[group], false);
                                Some(self.crowned(&mut encoder, person, cut, &mut adjusted_index, 1.0..h as f32))
                            }
                            None => None,
                        };
                        let shown = self.adjusted_target(adjusted_index, w, h);
                        adjusted_index += 1;
                        self.draw_fields(&mut encoder, frame, &below, person.as_ref(), &shown, &mut used)?;
                        *drawn = Some(shown);
                        continue;
                    }
                    let Some(frame) = &layer.three else { continue };
                    // Without an outline the whole picture stands there, so the speaker is never gone.
                    let shown = layer.person.as_deref().unwrap_or(&plain);
                    let below_too = layer.person.is_none().then_some(&below);
                    // Wider than the frame: footage cropped by it goes on beside it once the person is made smaller.
                    let room = crate::graphics::three::PERSON_ROOM;
                    let fits = (self.max_texture_dimension() as f32 / (w.max(h) as f32 * room)).min(1.0);
                    let (pw, ph) = ((w as f32 * room * fits) as u32, (h as f32 * room * fits) as u32);
                    let aside = [w as f32 * (room - 1.0) / 2.0, h as f32 * (room - 1.0) / 2.0];
                    let mut moved = shown.clone();
                    moved.corners = shown.corners.map(|c| [(c[0] + aside[0]) * fits, (c[1] + aside[1]) * fits]);
                    let person = self.adjusted_target(adjusted_index, pw, ph);
                    adjusted_index += 1;
                    let textures = self.layer_textures(
                        &moved,
                        below_too,
                        &mut used,
                        &mut encoder,
                        &mut effect_slots,
                        &mut key_slots,
                        (pw, ph),
                    )?;
                    let group = self.bind(&moved, textures.each_ref(), pw, ph, below_too.is_some());
                    let view = person.create_view(&Default::default());
                    self.draw_pass(&mut encoder, &view, [0.0; 4], &[group], false);
                    let person = if layer.person.is_some() {
                        self.crowned(&mut encoder, &moved, person, &mut adjusted_index, 1.0..ph as f32)
                    } else {
                        person
                    };
                    *drawn = Some(self.draw_three(
                        &mut encoder,
                        layer,
                        frame,
                        Some(&below),
                        Some(&person),
                        w,
                        h,
                        three_slots,
                    )?);
                    three_slots += 1;
                }
            }
            match draw {
                Draw::Layer(layer) => {
                    let hdr = Layer { transfer: if self.hdr { Transfer::Hlg } else { Transfer::Sdr }, ..layer.clone() };
                    let layer = if layer.fields.is_some() { &hdr } else { layer };
                    let textures = self.layer_textures(
                        layer,
                        drawn[0].as_ref(),
                        &mut used,
                        &mut encoder,
                        &mut effect_slots,
                        &mut key_slots,
                        (w, h),
                    )?;
                    bind_groups.push(self.bind(layer, textures.each_ref(), w, h, false));
                }
                Draw::Adjustment(layer) => {
                    // The picture below is in the frames' colour: HLG in an HDR export.
                    let layer =
                        &Layer { transfer: if self.hdr { Transfer::Hlg } else { layer.transfer }, ..layer.clone() };
                    let below = self.adjusted_target(adjusted_index, w, h);
                    adjusted_index += 1;
                    let view = below.create_view(&Default::default());
                    self.draw_pass(&mut encoder, &view, background, &bind_groups, false);
                    bind_groups.clear();
                    if layer.opacity < 1.0 {
                        let plain = Layer {
                            effects: Vec::new(),
                            transfer: layer.transfer,
                            ..crate::render::solid(&layer.image, w, h)
                        };
                        let textures =
                            self.layer_textures(&plain, Some(&below), &mut used, &mut encoder, &mut 0, &mut 0, (w, h))?;
                        bind_groups.push(self.bind(&plain, textures.each_ref(), w, h, true));
                    }
                    let textures = self.layer_textures(
                        layer,
                        Some(&below),
                        &mut used,
                        &mut encoder,
                        &mut effect_slots,
                        &mut 0,
                        (w, h),
                    )?;
                    bind_groups.push(self.bind(layer, textures.each_ref(), w, h, true));
                }
                Draw::Look { sides, pass } => {
                    let mut pictures = Vec::new();
                    for side in sides {
                        let mut groups = Vec::new();
                        for layer in side {
                            let textures = self.layer_textures(
                                layer,
                                None,
                                &mut used,
                                &mut encoder,
                                &mut effect_slots,
                                &mut key_slots,
                                (w, h),
                            )?;
                            groups.push(self.bind(layer, textures.each_ref(), w, h, false));
                        }
                        let picture = self.adjusted_target(adjusted_index, w, h);
                        adjusted_index += 1;
                        self.draw_pass(
                            &mut encoder,
                            &picture.create_view(&Default::default()),
                            [0.0; 4],
                            &groups,
                            false,
                        );
                        pictures.push(picture);
                    }
                    let shown = self.draw_look(&mut encoder, pass, [&pictures[0], &pictures[1]], (w, h))?;
                    looks = true;
                    let blank = Image::new(1, 1, Arc::new(vec![0; 4]));
                    let transfer = if self.hdr { Transfer::Hlg } else { Transfer::Sdr };
                    let plain = Layer { transfer, ..crate::render::solid(&blank, w, h) };
                    let textures =
                        self.layer_textures(&plain, Some(&shown), &mut used, &mut encoder, &mut 0, &mut 0, (w, h))?;
                    bind_groups.push(self.bind(&plain, textures.each_ref(), w, h, false));
                }
                Draw::Transition(pair) => {
                    let mut groups = Vec::new();
                    for (layer, drawn) in pair.iter().zip(&drawn) {
                        let textures = self.layer_textures(
                            layer,
                            drawn.as_ref(),
                            &mut used,
                            &mut encoder,
                            &mut effect_slots,
                            &mut key_slots,
                            (w, h),
                        )?;
                        groups.push(self.bind(layer, textures.each_ref(), w, h, false));
                    }
                    if self.transitions.get(transition_index).map(|t| (t.texture.width(), t.texture.height()))
                        != Some((w, h))
                    {
                        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("transition"),
                            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: self.frame_format(),
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        });
                        let view = texture.create_view(&Default::default());
                        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("transition"),
                            size: std::mem::size_of::<LayerUniform>() as u64,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        let blank = || self.blank.create_view(&Default::default());
                        let curve = self.blank_curve.create_view(&Default::default());
                        let lut = self.blank_lut.create_view(&Default::default());
                        let bind_group = self.bind_group(&uniform, [view.clone(), blank(), blank(), curve, lut]);
                        let target = TransitionTarget { texture, view, uniform, bind_group };
                        if transition_index == self.transitions.len() {
                            self.transitions.push(target);
                        } else {
                            self.transitions[transition_index] = target;
                        }
                    }
                    let target = &self.transitions[transition_index];
                    transition_index += 1;
                    self.draw_pass(&mut encoder, &target.view, [0.0; 4], &groups, true);
                    let uniform = LayerUniform {
                        corners: [
                            [-1.0, 1.0, 0.0, 0.0],
                            [1.0, 1.0, 1.0, 0.0],
                            [-1.0, -1.0, 0.0, 1.0],
                            [1.0, -1.0, 1.0, 1.0],
                        ],
                        local: [[0.0; 4]; 4],
                        recorded: [[0.0; 4]; 4],
                        // Its layers drew it in the frames' colour already: HLG stays HLG.
                        opacity: if self.hdr {
                            [1.0, Transfer::Hlg as u8 as f32, 0.0, 1.0]
                        } else {
                            [1.0, 0.0, 0.0, 0.0]
                        },
                        adjust: [0.0; 4],
                        effects: [0.0, 0.0, 1.0, 0.0],
                        grading: [0.0; 4],
                        clip: [0.0, 0.0, w as f32, h as f32],
                        mask: [0.0; 4],
                        border: [0.0; 4],
                        shadow: [0.0; 4],
                        matte: [0.0; 4],
                        fill: [0.0; 4],
                        color: [0.0; 4],
                        log_rows: [[0.0; 4]; 3],
                        cutout: [0.0; 4],
                        vector: [0.0; 4],
                        vector_half: [0.0; 4],
                        vector_fill: [0.0; 4],
                        vector_stroke: [0.0; 4],
                        reveal: [0.0; 4],
                        cuts: bytemuck::Zeroable::zeroed(),
                    };
                    self.queue.write_buffer(&target.uniform, 0, bytemuck::bytes_of(&uniform));
                    bind_groups.push(target.bind_group.clone());
                }
            }
        }
        self.textures.retain(|k, _| used.contains(k));
        self.keyed.truncate(key_slots);
        self.curves.retain(|k, _| used.contains(k));
        self.luts.retain(|k, _| used.contains(k));

        self.target(w, h);
        let target = self.target.as_ref().unwrap();
        self.draw_pass(&mut encoder, &target.view, background, &bind_groups, false);
        Ok((encoder, effect_slots > 0 || looks))
    }
}

/// 16-bit floats in 0..1 to 16-bit unsigned integers in place, both little-endian.
fn half_to_u16(bytes: &mut [u8]) {
    use half::slice::HalfFloatSliceExt as _;
    let mut halves: Vec<half::f16> = bytes.as_chunks::<2>().0.iter().map(|b| half::f16::from_le_bytes(*b)).collect();
    let mut floats = vec![0f32; halves.len()];
    halves.convert_to_f32_slice(&mut floats);
    halves.clear();
    for (out, value) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(floats) {
        *out = ((value.clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes();
    }
}

/// Waits for the frame submitted to `device`, looking at `stop` every `WAIT_SLICE`.
fn wait(device: &wgpu::Device, hung: bool, limit: Option<Duration>, stop: &AtomicBool) -> Result<()> {
    let started = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(GpuFault::Stopped.into());
        }
        let left = limit.map(|limit| limit.saturating_sub(started.elapsed()));
        let slice = left.map_or(WAIT_SLICE, |left| left.min(WAIT_SLICE));
        if hung {
            std::thread::sleep(slice);
        } else {
            match device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(slice) }) {
                Err(wgpu::PollError::Timeout) => {}
                polled => return polled.map(drop).context("GPU poll failed"),
            }
        }
        if let (Some(limit), Some(left)) = (limit, left)
            && left <= slice
        {
            return Err(GpuFault::Timeout(limit).into());
        }
    }
}

/// The next size on the way from `from` down to `shown`: the shown size times a power of the step, so every pixel of a
/// step lies within one shown pixel and the averages of the steps are the average a single reduction would take.
fn shrink_step(from: u32, shown: u32) -> u32 {
    let mut to = shown;
    while to < from.div_ceil(SHRINK_STEP) {
        to *= SHRINK_STEP;
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_adapter_draws_when_one_does_not_open() {
        let adapters = || ["Vulkan", "DirectX", "software"].into_iter().map(|name| (name.to_owned(), name));
        let tried = Mutex::new(Vec::new());
        let open = |working: &'static [&'static str]| {
            tried.lock().unwrap().clear();
            open_first(adapters(), |name| {
                tried.lock().unwrap().push(name);
                if working.contains(&name) { Ok(name) } else { bail!("no device") }
            })
        };
        assert_eq!(open(&["Vulkan", "DirectX", "software"]).unwrap(), "Vulkan");
        assert_eq!(*tried.lock().unwrap(), ["Vulkan"], "a working adapter costs no other");
        assert_eq!(open(&["DirectX", "software"]).unwrap(), "DirectX");
        assert_eq!(open(&["software"]).unwrap(), "software");
        let error = open(&[]).unwrap_err();
        assert_eq!(*tried.lock().unwrap(), ["Vulkan", "DirectX", "software"]);
        assert!(format!("{error:#}").contains("Update the graphics driver"), "{error:#}");
    }

    #[test]
    fn a_backend_name_wgpu_does_not_know_is_ignored() {
        let every = wgpu::Backends::all();
        for unknown in ["dx11", "", "noop"] {
            assert_eq!(backends(Some(unknown), every), every, "{unknown:?}");
        }
        assert_eq!(backends(None, every), every);
        let here = if cfg!(target_os = "macos") {
            ("Metal", wgpu::Backends::METAL)
        } else {
            ("dx11,vk", wgpu::Backends::VULKAN)
        };
        assert_eq!(backends(Some(here.0), every), here.1);
    }

    /// The first adapter is the one wgpu would choose, and every one that opens draws the same frame, SDR and HDR.
    #[test]
    fn adapters_draw_alike_in_the_order_wgpu_prefers() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
        let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        adapters.sort_by_key(|adapter| preference(adapter.get_info().device_type));
        let chosen = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .unwrap();
        assert_eq!(adapters[0].get_info(), chosen.get_info());
        for (adapter, hdr) in adapters.iter().flat_map(|adapter| [(adapter, false), (adapter, true)]) {
            let name = gpu_name(&adapter.get_info());
            let mut gpu = match Gpu::open(adapter, hdr, false) {
                Ok(gpu) => gpu,
                Err(e) if adapter.get_info() != chosen.get_info() => {
                    println!("{name}, HDR {hdr}, does not open: {e:#}");
                    continue;
                }
                Err(e) => panic!("{name}, HDR {hdr}: {e:#}"),
            };
            let frame = gpu.render(2, 2, [1.0, 1.0, 1.0, 1.0], &[]).unwrap();
            println!("{name}, HDR {hdr}: {frame:?}");
            assert_eq!(frame.len(), if hdr { 32 } else { 16 }, "{name}");
            assert!(hdr || frame.iter().all(|byte| *byte == 255), "{name}: {frame:?}");
        }
    }

    #[test]
    fn a_mask_in_the_preview_leaves_out_no_side_that_shows() {
        let picture: Vec<u8> = (0..160 * 240).flat_map(|i| [(i % 251) as u8, (i / 160) as u8, 200, 255]).collect();
        let image = Image::new(160, 240, Arc::new(picture));
        let ring = |n: usize, inner: f32| -> Vec<[f32; 2]> {
            let turn = |i: usize| i as f32 / n as f32 * std::f32::consts::TAU;
            let reach = |i: usize| if i.is_multiple_of(2) { 0.5 } else { inner };
            (0..n).map(|i| [0.5 + turn(i).cos() * reach(i), 0.5 + turn(i).sin() * reach(i)]).collect()
        };
        let crossed = vec![[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0], [0.5, 0.5], [0.5, 0.0]];
        let shapes = [
            (model::MaskKind::Heart, vec![]),
            (model::MaskKind::Star, vec![]),
            (model::MaskKind::Path, ring(64, 0.2)),
            (model::MaskKind::Path, ring(63, 0.49)),
            (model::MaskKind::Path, crossed),
        ];
        let mut gpus = [Gpu::new().unwrap(), Gpu::for_preview().unwrap()];
        for (kind, points) in &shapes {
            for (size, rotation, feather) in [
                (0.9, 0.0, 0.0),
                (0.9, 33.0, 0.02),
                (1.7, 90.0, 0.3),
                (0.5, 180.0, 1.0),
                (4.0, 7.0, 0.1),
                (0.01, 45.0, 0.0),
            ] {
                let mask = |x: f32, invert| model::Mask {
                    kind: *kind,
                    points: points.clone(),
                    width: size,
                    height: size * 0.8,
                    x,
                    rotation,
                    feather,
                    invert,
                    ..Default::default()
                };
                let mut layer = crate::render::solid(&image, 480, 720);
                layer.shape_masks = model::Masks(vec![mask(0.0, false), mask(0.2, true)]);
                let [exported, shown] = gpus
                    .each_mut()
                    .map(|gpu| gpu.render(480, 720, [0.0, 0.0, 0.0, 1.0], &[Draw::Layer(layer.clone())]).unwrap());
                let off = exported.iter().zip(&shown).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(off <= Some(2), "{kind:?} {} corners, {size} {rotation} {feather}: {off:?}", points.len());
            }
        }
    }

    #[test]
    fn effects_left_undrawn_outside_the_picture_change_no_pixel_of_an_export() {
        let picture: Vec<u8> = (0..160 * 90).flat_map(|i| [(i * 7 % 251) as u8, (i / 160) as u8, 200, 255]).collect();
        let image = Image::new(160, 90, Arc::new(picture));
        let smear = "fn effect(p: Pixel) -> vec4<f32> {
            return (nuzky_source(p.uv + vec2<f32>(0.05, 0.1)) + nuzky_source(p.uv - vec2<f32>(0.1, 0.05))) * 0.5;
        }";
        let shader = crate::plugin_effects::shader(Default::default(), smear);
        let (w, h) = (270, 480);
        for hdr in [false, true] {
            let mut gpu = Gpu::with_range(hdr).unwrap();
            gpu.prepare_effect(1, &shader).unwrap();
            for (scale, turn, x, uv_rotation, blur) in [
                (1.0, 0.0, 0.0, 0, 0.0),
                (3.2, 0.0, 0.0, 0, 0.0),
                (3.2, 0.0, 300.0, 180, 0.0),
                (3.6, 31.0, -200.0, 90, 0.0),
                (1.4, 270.0, 90.0, 270, 9.0),
                (0.4, 200.0, 120.0, 0, 3.0),
            ] {
                let upright = if uv_rotation % 180 == 90 { (90.0, 160.0) } else { (160.0, 90.0) };
                let fit = w as f32 / upright.0;
                let t = model::Transform { x: x / w as f32, scale, rotation: turn, ..Default::default() };
                let size = (upright.0 * fit * scale, upright.1 * fit * scale);
                let shown = [size.0.ceil() as u32, size.1.ceil() as u32];
                let grid = shown.map(|side| side * 2);
                let pass = EffectPass {
                    key: 1,
                    size: [size.0, size.1],
                    grid,
                    whole_grid: grid,
                    shown,
                    time: 0.0,
                    duration: 1.0,
                    seed: 1,
                    frame: [0.0, 0.0, 1.0, 1.0],
                    params: [0.0; 16],
                    transition: false,
                };
                let mut layer = crate::render::solid(&image, w, h);
                layer.corners = crate::render::quad(&t, size, w as f32, h as f32, 1.0);
                (layer.uv_rotation, layer.mirror, layer.blur) = (uv_rotation, scale > 3.0, blur);
                layer.effects = vec![pass.clone(), pass];
                let [some, all] = [false, true].map(|unseen_too| {
                    gpu.unseen_too = unseen_too;
                    gpu.render(w, h, [0.0, 0.0, 0.0, 1.0], &[Draw::Layer(layer.clone())]).unwrap()
                });
                assert!(some == all, "scale {scale}, turned {turn}, moved {x}, stored {uv_rotation}, blur {blur}");
            }
        }
    }

    /// A transition that passes a picture on leaves its light as it was in an HDR export, highlights included, so the
    /// picture does not jump where a transition starts and ends.
    #[test]
    fn a_transition_keeps_the_light_of_an_hdr_export() {
        let mut gpu = Gpu::with_range(true).unwrap();
        let kind = crate::plugin_effects::EffectKind::Transition;
        let source = "fn transition(p: Pixel) -> vec4<f32> { return nuzky_from(p.uv); }";
        gpu.prepare_effect(1, &crate::plugin_effects::shader(kind, source)).unwrap();
        for texel in [[20, 20, 20, 255], [128, 90, 60, 255], [191, 191, 191, 255], [250, 240, 230, 255]] {
            let image = Image::new(1, 1, Arc::new(texel.to_vec()));
            let side = Layer { transfer: Transfer::Hlg, ..crate::render::solid(&image, 2, 2) };
            let pass = LookPass {
                key: 1,
                size: [2.0; 2],
                progress: 0.0,
                time: 0.0,
                duration: 1.0,
                seed: 0,
                params: [0.0; 16],
            };
            let look = Draw::Look { sides: [vec![side.clone()], Vec::new()], pass };
            let mut drawn = |draw: Draw| gpu.render(2, 2, [0.0, 0.0, 0.0, 1.0], &[draw]).unwrap();
            let (with, without) = (drawn(look), drawn(Draw::Layer(side)));
            let light = |bytes: &[u8]| -> Vec<i32> {
                bytes.as_chunks::<2>().0.iter().map(|b| i32::from(u16::from_le_bytes(*b))).collect()
            };
            let off = light(&with).iter().zip(light(&without)).map(|(a, b)| (a - b).abs()).max().unwrap();
            assert!(off < 330, "{texel:?} is {off} of 65535 off");
        }
    }

    /// Preview keeps drawing while an export or an agent's contact sheet starts its own renderer.
    /// The Vulkan loader freed driver records under the drawing threads and crashed the process.
    /// With an effect the picture comes out of it SDR, while the blurred footage behind the person is still HLG: it is
    /// tone mapped on its own, as it is without the effect.
    #[test]
    fn hdr_footage_behind_an_effect_is_tone_mapped_as_without_it() {
        let mut gpu = Gpu::new().unwrap();
        let shader =
            crate::plugin_effects::shader(Default::default(), "fn effect(p: Pixel) -> vec4<f32> { return p.color; }");
        gpu.prepare_effect(1, &shader).unwrap();
        let grey = |v: u8, a: u8| Image::new(1, 1, Arc::new(vec![v, v, v, a]));
        // Nobody in the matte, so all that shows is the footage.
        let matte = Matte { alpha: Some(grey(0, 0)), fill: Fill::Footage(grey(150, 255)) };
        let mut layer = Layer {
            image: grey(200, 255),
            corners: [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
            uv_rotation: 0,
            mirror: false,
            warp: None,
            opacity: 1.0,
            adjust: Adjust::default(),
            blur: 0.0,
            clip: None,
            reveal: None,
            transfer: Transfer::Hlg,
            mask: None,
            shape_masks: Default::default(),
            key: None,
            matte: Some(Box::new(matte)),
            effects: Vec::new(),
            color: Default::default(),
            vector: None,
            person: None,
            fields: None,
            three: None,
        };
        let without = gpu.render(2, 2, [0.0, 0.0, 0.0, 1.0], &[Draw::Layer(layer.clone())]).unwrap();
        assert!(without[0] < 140, "the footage is tone mapped: {:?}", &without[..4]);
        layer.effects = vec![EffectPass {
            key: 1,
            size: [2.0; 2],
            grid: [2; 2],
            whole_grid: [2; 2],
            shown: [2; 2],
            time: 0.0,
            duration: 1.0,
            seed: 0,
            frame: [0.0, 0.0, 1.0, 1.0],
            params: [0.0; 16],
            transition: false,
        }];
        let with = gpu.render(2, 2, [0.0, 0.0, 0.0, 1.0], &[Draw::Layer(layer)]).unwrap();
        assert!(with.iter().zip(&without).all(|(a, b)| a.abs_diff(*b) <= 1), "{:?} vs {:?}", &with[..4], &without[..4]);
    }

    #[test]
    fn renderers_start_and_stop_while_others_draw() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let draw = |gpu: &mut Gpu| {
            let layer = Layer {
                image: Image::new(1, 1, Arc::new(vec![80, 100, 120, 255])),
                corners: [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
                uv_rotation: 0,
                mirror: false,
                warp: None,
                opacity: 1.0,
                adjust: Adjust::default(),
                blur: 0.0,
                clip: None,
                reveal: None,
                transfer: Transfer::Sdr,
                mask: None,
                shape_masks: Default::default(),
                matte: None,
                key: None,
                effects: Vec::new(),
                color: Default::default(),
                vector: None,
                person: None,
                fields: None,
                three: None,
            };
            assert_eq!(gpu.render(1, 1, [0.0; 4], &[Draw::Layer(layer)]).unwrap(), [80, 100, 120, 255]);
        };
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let mut gpu = Gpu::new().unwrap();
                    while !done.load(Ordering::Relaxed) {
                        draw(&mut gpu);
                    }
                });
            }
            let starters: Vec<_> =
                (0..4).map(|_| scope.spawn(|| (0..8).for_each(|_| draw(&mut Gpu::new().unwrap())))).collect();
            let started: Vec<_> = starters.into_iter().map(|starter| starter.join()).collect();
            done.store(true, Ordering::Relaxed);
            for result in started {
                if let Err(panic) = result {
                    std::panic::resume_unwind(panic);
                }
            }
        });
    }
}
