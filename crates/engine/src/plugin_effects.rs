//! Effects from plugins: one WGSL function each, `fn effect(p: Pixel) -> vec4<f32>` in
//! `plugins/<id>/effects/<effect>.wgsl`. Nuzky checks the function with naga, wraps it in a shader of its own that
//! owns the only texture and uniform, and draws a clip's picture through it before the compositor places the layer,
//! so the preview, export, saved frames and covers show the same thing. The project keeps only the effect's name,
//! version and values; a computer without the plugin opens and exports the project without the effect and says so.
//! An effect whose manifest says `"kind": "transition"` writes `fn transition(p: Pixel) -> vec4<f32>` instead and gets
//! the pictures before and after a cut; one of `"kind": "color"` sees only its own pixel.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use naga::{AddressSpace, Expression, Handle, Statement, TypeInner};
use serde::{Deserialize, Serialize};

use crate::model::{Clip, Effect, EffectValue, Project};

/// The newest plugin API, which `nuzky_mcp::plugins` runs too. Manifests hold effects from API 2 on.
pub const API: u64 = 4;
/// The first API whose effects have a `kind`.
pub const KINDS_API: u64 = 4;
pub const MAX_SOURCE_BYTES: u64 = 16 << 10;
/// Floats the params of one effect take together: a number or a toggle takes one, a colour three.
pub const MAX_PARAM_FLOATS: usize = 16;
pub const MAX_PLUGIN_EFFECTS: usize = 8;
/// What one pixel of an effect may cost: expressions over everything it calls, and reads of the picture.
pub const MAX_EXPRESSIONS: usize = 4096;
pub const MAX_SOURCE_READS: usize = 16;
/// The largest value an effect's own code may hold, so no shader asks the GPU for megabytes per pixel.
const MAX_VARIABLE_BYTES: u32 = 1024;
/// Nuzky's functions every effect may call; the others are its own parts, such as the texel read `nuzky_source` counts.
const HELPERS: [&str; 4] = ["nuzky_hash", "nuzky_random", "nuzky_noise", "nuzky_duration"];
const MAX_MANIFEST_BYTES: u64 = 64 << 10;

/// What an effect draws over, which decides the function it writes and what that may read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectKind {
    /// A clip's picture.
    #[default]
    Effect,
    /// A clip's colours: it gets its own pixel and reads no other.
    Color,
    /// The frame between two clips, from the picture of the first and of the second.
    Transition,
}

impl EffectKind {
    fn function(self) -> &'static str {
        if self == Self::Transition { "transition" } else { "effect" }
    }

    /// Nuzky's functions that read a picture, each of which counts as a read.
    fn sources(self) -> &'static [&'static str] {
        match self {
            Self::Effect => &["nuzky_source"],
            Self::Color => &[],
            Self::Transition => &["nuzky_from", "nuzky_to"],
        }
    }

    fn may_call(self, name: &str) -> bool {
        HELPERS.contains(&name) || self.sources().contains(&name) || (self != Self::Transition && name == "nuzky_frame")
    }

    /// A message about an effect in the words of this kind.
    fn worded(self, why: String) -> String {
        let words: &[(&str, &str)] = match self {
            Self::Effect => &[],
            Self::Color => &[
                ("an effect", "a colour effect"),
                ("read the picture with nuzky_source(uv)", "its colour is p.color"),
                ("only nuzky_source, nuzky_hash", "only nuzky_hash"),
            ],
            Self::Transition => &[
                ("fn effect(", "fn transition("),
                ("an effect", "a transition"),
                ("effect must", "transition must"),
                ("effect reads the picture", "transition reads the pictures"),
                ("effect takes", "transition takes"),
                ("the picture with nuzky_source(uv)", "the pictures with nuzky_from(uv) and nuzky_to(uv)"),
                ("through nuzky_source", "through nuzky_from and nuzky_to"),
                ("only nuzky_source,", "only nuzky_from, nuzky_to,"),
            ],
        };
        words.iter().fold(why, |why, (from, to)| why.replace(from, to))
    }
}

/// An effect's setting, the same shapes as a plugin's number, toggle and colour inputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum EffectParam {
    Number {
        id: String,
        label: String,
        min: f64,
        max: f64,
        step: f64,
        default: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    Toggle {
        id: String,
        label: String,
        default: bool,
    },
    Color {
        id: String,
        label: String,
        default: String,
    },
}

impl EffectParam {
    pub fn id(&self) -> &str {
        match self {
            Self::Number { id, .. } | Self::Toggle { id, .. } | Self::Color { id, .. } => id,
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Number { label, .. } | Self::Toggle { label, .. } | Self::Color { label, .. } => label,
        }
    }

    fn floats(&self) -> usize {
        if matches!(self, Self::Color { .. }) { 3 } else { 1 }
    }

    /// The value as drawn: `value` when it fits the param, else its default.
    fn bounded(&self, value: Option<&EffectValue>, out: &mut Vec<f32>) {
        match (self, value) {
            (Self::Number { min, max, .. }, Some(EffectValue::Number(v))) if v.is_finite() => {
                out.push(v.clamp(*min, *max) as f32)
            }
            (Self::Number { default, .. }, _) => out.push(*default as f32),
            (Self::Toggle { .. }, Some(EffectValue::Toggle(on))) => out.push(*on as u8 as f32),
            (Self::Toggle { default, .. }, _) => out.push(*default as u8 as f32),
            (Self::Color { default, .. }, value) => {
                let given = match value {
                    Some(EffectValue::Color(text)) if is_color(text) => text,
                    _ => default,
                };
                let [r, g, b, _] = crate::model::parse_color(given);
                out.extend([r, g, b]);
            }
        }
    }
}

/// One entry of a manifest's `effects`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectDef {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_effect")]
    pub kind: EffectKind,
    #[serde(default)]
    pub params: Vec<EffectParam>,
}

fn is_effect(kind: &EffectKind) -> bool {
    *kind == EffectKind::Effect
}

impl EffectDef {
    /// The params of `effect` bounded by this manifest, in the slots of `Pixel.params`.
    pub fn pack(&self, values: &BTreeMap<String, EffectValue>) -> [f32; MAX_PARAM_FLOATS] {
        let mut floats = Vec::with_capacity(MAX_PARAM_FLOATS);
        for param in &self.params {
            param.bounded(values.get(param.id()), &mut floats);
        }
        let mut out = [0.0; MAX_PARAM_FLOATS];
        for (slot, value) in out.iter_mut().zip(floats) {
            *slot = value;
        }
        out
    }
}

pub fn is_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

pub fn is_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn short(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains('\n')
}

/// Checks a manifest's `effects`; the message names the field, as after "plugin.json: ".
pub fn check_defs(defs: &[EffectDef]) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    for def in defs {
        if !is_id(&def.id) || !ids.insert(def.id.as_str()) {
            return Err(format!(
                "effect id {:?} must be distinct, 1 to 40 lowercase letters, digits and dashes",
                def.id
            ));
        }
        if !short(&def.name, 40) {
            return Err(format!("the name of effect {} needs 1 to 40 characters", def.id));
        }
        let mut params = std::collections::HashSet::new();
        for param in &def.params {
            let id = param.id();
            if !(1..=40).contains(&id.len())
                || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || !params.insert(id)
            {
                return Err(format!(
                    "param id {id:?} of effect {} must be distinct, 1 to 40 letters, digits and _",
                    def.id
                ));
            }
            if !short(param.label(), 40) {
                return Err(format!("the label of param {id} of effect {} needs 1 to 40 characters", def.id));
            }
            let fits = match param {
                EffectParam::Number { min, max, step, default, unit, .. } => {
                    min.is_finite()
                        && max.is_finite()
                        && min < max
                        && step.is_finite()
                        && *step > 0.0
                        && (min..=max).contains(&default)
                        && unit.as_ref().is_none_or(|unit| unit.chars().count() <= 12)
                }
                EffectParam::Toggle { .. } => true,
                EffectParam::Color { default, .. } => is_color(default),
            };
            if !fits {
                return Err(format!(
                    "param {id} of effect {} needs min below max, a positive step, a default between them, a unit of at most 12 characters and a colour written #RRGGBB",
                    def.id
                ));
            }
        }
        let floats: usize = def.params.iter().map(EffectParam::floats).sum();
        if floats > MAX_PARAM_FLOATS {
            return Err(format!(
                "the params of effect {} take {floats} floats; at most {MAX_PARAM_FLOATS} (a number or toggle takes 1, a colour 3)",
                def.id
            ));
        }
    }
    Ok(())
}

/// What the effect's function gets for each pixel, and the helpers it may call. Every name that starts with
/// `nuzky_` is Nuzky's.
const COMMON: &str = r#"
struct nuzky_uniforms {
    to_texture: vec4<f32>,
    to_upright: vec4<f32>,
    offsets: vec4<f32>,
    info: vec4<f32>,
    clip: vec4<f32>,
    seed: vec4<u32>,
    frame: vec4<f32>,
    params: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> nuzky_effect: nuzky_uniforms;
@group(0) @binding(1) var nuzky_tex: texture_2d<f32>;
"#;

const EFFECT: &str = r#"
struct Pixel {
    uv: vec2<f32>,
    color: vec4<f32>,
    size: vec2<f32>,
    time: f32,
    seed: u32,
    params: array<f32, 16>,
};

fn nuzky_texel(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    let c = textureLoad(nuzky_tex, clamp(p, vec2<i32>(0), size - 1), 0);
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn nuzky_source(uv: vec2<f32>) -> vec4<f32> {
    let u = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let t = nuzky_effect.to_texture.xy * u.x + nuzky_effect.to_texture.zw * u.y + nuzky_effect.offsets.xy;
    let size = vec2<i32>(textureDimensions(nuzky_tex));
    let p = t * vec2<f32>(size) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let top = mix(nuzky_texel(i, size), nuzky_texel(i + vec2<i32>(1, 0), size), f.x);
    let bottom = mix(nuzky_texel(i + vec2<i32>(0, 1), size), nuzky_texel(i + 1, size), f.x);
    let c = mix(top, bottom, f.y);
    var rgb = select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0);
"#;

const EFFECT_PIXEL: &str = r#"
fn nuzky_frame() -> vec4<f32> {
    return nuzky_effect.frame;
}

fn nuzky_pixel(uv: vec2<f32>) -> Pixel {
    var p: Pixel;
    p.uv = uv;
    p.color = nuzky_source(p.uv);
    return p;
}
"#;

/// The end of `nuzky_source`: an effect gets SDR.
const READ: &str = r#"
    if nuzky_effect.info.w > 0.0 {
        rgb = nuzky_hdr_to_sdr(rgb, nuzky_effect.info.w);
    }
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
}
"#;
const SHOWN: &str = r#"
fn nuzky_shown(c: vec4<f32>) -> vec4<f32> {
    return clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
}
"#;

/// The same for the effects of built-in transitions: in an HDR export they get the picture's own light and give it back
/// encoded as it was, so a transition changes no brightness. Plugins are checked without it, as each read would count
/// against what they may cost.
const LIGHT_READ: &str = r#"
    if nuzky_effect.clip.z > 0.0 {
        return vec4<f32>(nuzky_open(rgb, nuzky_effect.info.w), c.a);
    }
    if nuzky_effect.info.w > 0.0 {
        rgb = nuzky_hdr_to_sdr(rgb, nuzky_effect.info.w);
    }
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
}
"#;
const LIGHT_SHOWN: &str = r#"
// The inverse of `nuzky_bt709_to_bt2020` to the last digit: HLG's square root near black shows an error of 0.0001.
const nuzky_open_bt709 = mat3x3<f32>(
    vec3<f32>(1.66051121, -0.12456141, -0.01816769),
    vec3<f32>(-0.58771059, 1.13296051, -0.10056060),
    vec3<f32>(-0.07280062, -0.00839911, 1.11872828),
);

// PQ or HLG as BT.709 encoded as SDR is, 1 at reference white, with brighter light above 1 and colours outside BT.709
// below 0. `nuzky_close` is its inverse, but next to black.
fn nuzky_open(rgb: vec3<f32>, transfer: f32) -> vec3<f32> {
    let e = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    var display: vec3<f32>;
    if transfer < 1.5 {
        display = nuzky_pq_to_nits(e) / 1000.0;
    } else {
        let scene = select((exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0, e * e / 3.0, e <= vec3<f32>(0.5));
        display = scene * pow(max(dot(scene, nuzky_bt2020_luma), 1e-6), 0.2);
    }
    let light = nuzky_open_bt709 * display / 0.203;
    return sign(light) * pow(abs(light), vec3<f32>(1.0 / 2.4));
}

fn nuzky_close(c: vec3<f32>, transfer: f32) -> vec3<f32> {
    let display = max(nuzky_bt709_to_bt2020 * (sign(c) * pow(abs(c), vec3<f32>(2.4))) * 0.203, vec3<f32>(0.0));
    if transfer < 1.5 {
        let p = pow(min(display / 10.0, vec3<f32>(1.0)), vec3<f32>(0.1593017578125));
        return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), vec3<f32>(78.84375));
    }
    return nuzky_display_to_hlg(display);
}

fn nuzky_shown(c: vec4<f32>) -> vec4<f32> {
    if nuzky_effect.clip.z > 0.0 {
        return vec4<f32>(nuzky_close(c.rgb, nuzky_effect.info.w), clamp(c.a, 0.0, 1.0));
    }
    return clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
}
"#;

/// The pictures of a transition are whole frames, premultiplied, the same size as the output.
const TRANSITION: &str = r#"
struct Pixel {
    uv: vec2<f32>,
    progress: f32,
    size: vec2<f32>,
    time: f32,
    seed: u32,
    params: array<f32, 16>,
};
@group(0) @binding(2) var nuzky_next: texture_2d<f32>;

fn nuzky_straight(c: vec4<f32>) -> vec4<f32> {
    let rgb = clamp(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0), vec3<f32>(0.0), vec3<f32>(1.0));
    if nuzky_effect.info.w > 0.0 {
        return vec4<f32>(nuzky_hlg_to_wide(rgb), c.a);
    }
    return vec4<f32>(rgb, c.a);
}

// HLG as a transition sees it in an HDR export: encoded as SDR is, with 1 at reference white and brighter light above
// it, so a picture a transition passes on comes out as it went in. The primaries stay BT.2020.
fn nuzky_hlg_to_wide(e: vec3<f32>) -> vec3<f32> {
    let scene = select((exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0, e * e / 3.0, e <= vec3<f32>(0.5));
    let display = scene * pow(max(dot(scene, nuzky_bt2020_luma), 1e-6), 0.2);
    return pow(max(display / 0.203, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4));
}

fn nuzky_shown(c: vec4<f32>) -> vec4<f32> {
    let a = clamp(c.a, 0.0, 1.0);
    if nuzky_effect.info.w > 0.0 {
        return vec4<f32>(nuzky_display_to_hlg(pow(max(c.rgb, vec3<f32>(0.0)), vec3<f32>(2.4)) * 0.203), a);
    }
    return vec4<f32>(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), a);
}

fn nuzky_from(uv: vec2<f32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(nuzky_tex)) - 1;
    let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(textureDimensions(nuzky_tex)) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let zero = vec2<i32>(0);
    let top = mix(textureLoad(nuzky_tex, clamp(i, zero, last), 0), textureLoad(nuzky_tex, clamp(i + vec2<i32>(1, 0), zero, last), 0), f.x);
    let bottom = mix(textureLoad(nuzky_tex, clamp(i + vec2<i32>(0, 1), zero, last), 0), textureLoad(nuzky_tex, clamp(i + 1, zero, last), 0), f.x);
    return nuzky_straight(mix(top, bottom, f.y));
}

fn nuzky_to(uv: vec2<f32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(nuzky_next)) - 1;
    let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(textureDimensions(nuzky_next)) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let zero = vec2<i32>(0);
    let top = mix(textureLoad(nuzky_next, clamp(i, zero, last), 0), textureLoad(nuzky_next, clamp(i + vec2<i32>(1, 0), zero, last), 0), f.x);
    let bottom = mix(textureLoad(nuzky_next, clamp(i + vec2<i32>(0, 1), zero, last), 0), textureLoad(nuzky_next, clamp(i + 1, zero, last), 0), f.x);
    return nuzky_straight(mix(top, bottom, f.y));
}

fn nuzky_pixel(uv: vec2<f32>) -> Pixel {
    var p: Pixel;
    p.uv = uv;
    p.progress = nuzky_effect.clip.y;
    return p;
}
"#;

const SHARED: &str = r#"
fn nuzky_mix3(v0: vec3<u32>) -> vec3<u32> {
    var v = v0 * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

fn nuzky_hash(v: vec3<u32>) -> u32 {
    return nuzky_mix3(v).x;
}

fn nuzky_duration() -> f32 {
    return nuzky_effect.clip.x;
}

fn nuzky_random(v: vec3<u32>) -> f32 {
    return f32(nuzky_hash(v) >> 8u) / 16777216.0;
}

fn nuzky_noise(p: vec2<f32>, seed: u32) -> f32 {
    let cell = floor(p);
    let f = p - cell;
    let c = bitcast<vec2<u32>>(vec2<i32>(cell));
    let a = nuzky_random(vec3<u32>(c, seed));
    let b = nuzky_random(vec3<u32>(c + vec2<u32>(1u, 0u), seed));
    let d = nuzky_random(vec3<u32>(c + vec2<u32>(0u, 1u), seed));
    let e = nuzky_random(vec3<u32>(c + vec2<u32>(1u, 1u), seed));
    let s = f * f * (3.0 - 2.0 * f);
    return mix(mix(a, b, s.x), mix(d, e, s.x), s.y);
}

struct nuzky_vertex {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn nuzky_vs(@builtin(vertex_index) i: u32) -> nuzky_vertex {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    var out: nuzky_vertex;
    out.pos = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn nuzky_fs(in: nuzky_vertex) -> @location(0) vec4<f32> {
    let uv = nuzky_effect.to_upright.xy * in.uv.x + nuzky_effect.to_upright.zw * in.uv.y + nuzky_effect.offsets.zw;
    var p = nuzky_pixel(uv);
    p.size = nuzky_effect.info.xy;
    p.time = nuzky_effect.info.z;
    p.seed = nuzky_effect.seed.x;
    for (var k = 0; k < 16; k += 1) {
        p.params[k] = nuzky_effect.params[k / 4][k % 4];
    }
    let c = nuzky_function(p);
    // NaN and infinity have every exponent bit set; a compiler may fold `c == c` away.
    let finite = (bitcast<vec4<u32>>(c) & vec4<u32>(0x7f800000u)) != vec4<u32>(0x7f800000u);
    return nuzky_shown(select(vec4<f32>(0.0), c, finite));
}
"#;

/// The whole shader of an effect: its function first, so naga's lines are the file's.
pub fn shader(kind: EffectKind, source: &str) -> String {
    let own = match kind {
        EffectKind::Transition => TRANSITION.to_owned(),
        EffectKind::Effect | EffectKind::Color => format!("{EFFECT}{READ}{EFFECT_PIXEL}{SHOWN}"),
    };
    wrapped(kind, source, &own)
}

/// `shader` for the effect a built-in transition draws.
fn transition_shader(source: &str) -> String {
    wrapped(EffectKind::Effect, source, &format!("{EFFECT}{LIGHT_READ}{EFFECT_PIXEL}{LIGHT_SHOWN}"))
}

fn wrapped(kind: EffectKind, source: &str, own: &str) -> String {
    let shared = SHARED.replace("nuzky_function", kind.function());
    format!("{source}\n{COMMON}{own}{shared}{}", crate::gpu::HDR_WGSL)
}

type Names = std::collections::HashSet<String>;

/// Names the wrapper of a kind declares, so whatever else a shader declares is the plugin's.
fn nuzky_names(kind: EffectKind) -> &'static Names {
    static EFFECTS: LazyLock<Names> = LazyLock::new(|| wrapper_names(EffectKind::Effect));
    static TRANSITIONS: LazyLock<Names> = LazyLock::new(|| wrapper_names(EffectKind::Transition));
    if kind == EffectKind::Transition { &TRANSITIONS } else { &EFFECTS }
}

fn wrapper_names(kind: EffectKind) -> Names {
    let plain = format!("fn {}(p: Pixel) -> vec4<f32> {{ return vec4<f32>(p.uv, 0.0, 1.0); }}", kind.function());
    let module = naga::front::wgsl::parse_str(&shader(kind, &plain)).expect("the effect wrapper parses");
    let mut names: Names = declared(&module).map(|(name, _)| name.to_owned()).collect();
    names.remove(kind.function());
    names
}

enum Item {
    Function(Handle<naga::Function>),
    Other(naga::Span),
}

fn declared(module: &naga::Module) -> impl Iterator<Item = (&str, Item)> {
    let functions = module.functions.iter().filter_map(|(h, f)| Some((f.name.as_deref()?, Item::Function(h))));
    let constants = module
        .constants
        .iter()
        .filter_map(|(h, c)| Some((c.name.as_deref()?, Item::Other(module.constants.get_span(h)))));
    let globals = module
        .global_variables
        .iter()
        .filter_map(|(h, g)| Some((g.name.as_deref()?, Item::Other(module.global_variables.get_span(h)))));
    let types =
        module.types.iter().filter_map(|(h, t)| Some((t.name.as_deref()?, Item::Other(module.types.get_span(h)))));
    functions.chain(constants).chain(globals).chain(types)
}

/// Where in the effect's file, as `line:column: `, when the span lies in it.
fn at(full: &str, source_len: usize, span: naga::Span) -> String {
    match span.to_range() {
        Some(range) if range.start < source_len => {
            let location = span.location(full);
            format!("{}:{}: ", location.line_number, location.line_position)
        }
        _ => String::new(),
    }
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        let more = inner.to_string();
        if !text.contains(&more) {
            text = format!("{text}: {more}");
        }
        source = inner.source();
    }
    text
}

/// Checks an effect's WGSL as `save_plugin` and the renderer do. The error starts with `line:column: ` when it
/// points into the file.
pub fn check(kind: EffectKind, source: &str) -> Result<(), String> {
    checked(kind, source).map_err(|why| kind.worded(why))
}

fn checked(kind: EffectKind, source: &str) -> Result<(), String> {
    if source.len() as u64 > MAX_SOURCE_BYTES {
        return Err(format!("larger than {} KB", MAX_SOURCE_BYTES >> 10));
    }
    reserved_names(source)?;
    let full = shader(kind, source);
    let module = naga::front::wgsl::parse_str(&full)
        .map_err(|e| located(&full, source.len(), e.labels().map(|(span, _)| span), e.message()))?;
    rules(kind, &module, &full, source.len())?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| located(&full, source.len(), e.spans().map(|(span, _)| *span), &chain(e.as_inner())))?;
    sizes(nuzky_names(kind), &module, &info, &|span| at(&full, source.len(), span))
}

/// Checks code an agent wrote into a shader of Nuzky's own, `host`, in place of `plain`, which does nothing: the same
/// rules as for an effect, so it reads no texture or buffer, has no loops and costs a bounded amount per pixel. Of the
/// host's functions it may call `callable`. The error starts with `line:column: ` when it points into the code.
pub(crate) fn check_hook(source: &str, host: &str, plain: &str, callable: &[&str]) -> Result<(), String> {
    if source.len() as u64 > MAX_SOURCE_BYTES {
        return Err(format!("larger than {} KB", MAX_SOURCE_BYTES >> 10));
    }
    reserved_names(source)?;
    let hook = plain.strip_prefix("fn ").and_then(|p| p.split('(').next()).unwrap_or_default();
    let ours = naga::front::wgsl::parse_str(&format!("{plain}\n{host}")).map_err(|e| e.message().to_owned())?;
    let mut names: std::collections::HashSet<&str> = declared(&ours).map(|(name, _)| name).collect();
    names.remove(hook);
    let full = format!("{source}\n{host}");
    let at = |span| at(&full, source.len(), span);
    let place = |spans: &mut dyn Iterator<Item = naga::Span>, message: &str| match spans
        .map(&at)
        .find(|place| !place.is_empty())
    {
        Some(place) => format!("{place}{message}"),
        None => format!(
            "{message} (write {} and the functions it calls)",
            plain.split('{').next().unwrap_or_default().trim()
        ),
    };
    let module =
        naga::front::wgsl::parse_str(&full).map_err(|e| place(&mut e.labels().map(|(span, _)| span), e.message()))?;
    let entries = |m: &naga::Module| m.entry_points.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    if entries(&module).len() != entries(&ours).len() || module.overrides.iter().next().is_some() {
        return Err("no entry points or override constants of its own".into());
    }
    let ctx = module.to_ctx();
    for (name, item) in declared(&module) {
        if name.starts_with("nuzky_") && !names.contains(name) {
            let span = match item {
                Item::Function(h) => module.functions.get_span(h),
                Item::Other(span) => span,
            };
            return Err(format!("{}names starting with nuzky_ are Nuzky's; rename {name}", at(span)));
        }
    }
    let mut foreign = Vec::new();
    for (h, global) in module.global_variables.iter() {
        if names.contains(global.name.as_deref().unwrap_or_default()) {
            continue;
        }
        foreign.push(h);
        let small = module.types[global.ty].inner.size(ctx) <= MAX_VARIABLE_BYTES;
        if global.space != AddressSpace::Private || !small {
            let span = module.global_variables.get_span(h);
            return Err(format!("{}only small var<private> globals; no buffers or textures", at(span)));
        }
    }
    let helper = |callee: Handle<naga::Function>| {
        let name = module.functions[callee].name.as_deref().unwrap_or_default();
        !names.contains(name) || callable.contains(&name)
    };
    let mut cost: HashMap<Handle<naga::Function>, usize> = HashMap::new();
    let mut whole = None;
    for (h, function) in module.functions.iter() {
        let name = function.name.as_deref().unwrap_or_default();
        if !names.contains(name) {
            let big = |ty: Handle<naga::Type>| module.types[ty].inner.size(ctx) > MAX_VARIABLE_BYTES;
            if function.local_variables.iter().any(|(_, local)| big(local.ty)) {
                let span = module.functions.get_span(h);
                return Err(format!("{}a variable takes at most {MAX_VARIABLE_BYTES} bytes", at(span)));
            }
            for (e, expression) in function.expressions.iter() {
                if let Some(what) = forbidden_expression(&module, expression) {
                    return Err(format!("{}it cannot use {what}", at(function.expressions.get_span(e))));
                }
            }
            statements(&function.body, &at, &helper).map_err(|why| {
                why.replace("an effect cannot use", "it cannot use").replace(
                    "only nuzky_source, nuzky_hash, nuzky_random and nuzky_noise",
                    &format!("only {}", callable.join(", ")),
                )
            })?;
        }
        let mut total = function.expressions.len();
        calls(&function.body, &mut |callee| total = total.saturating_add(cost.get(&callee).copied().unwrap_or(0)));
        cost.insert(h, total);
        if name == hook {
            whole = Some(total);
        }
    }
    match whole {
        None => return Err(format!("needs {}", plain.split('{').next().unwrap_or_default().trim())),
        Some(total) if total > MAX_EXPRESSIONS => {
            return Err(format!("{total} operations per pixel with what it calls; at most {MAX_EXPRESSIONS}"));
        }
        Some(_) => {}
    }
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| place(&mut e.spans().map(|(span, _)| *span), &chain(e.as_inner())))?;
    for (h, function) in module.functions.iter() {
        if names.contains(function.name.as_deref().unwrap_or_default()) {
            continue;
        }
        for (e, _) in function.expressions.iter() {
            if info[h][e].ty.inner_with(&module.types).size(ctx) > MAX_VARIABLE_BYTES {
                return Err(format!(
                    "{}a value takes at most {MAX_VARIABLE_BYTES} bytes",
                    at(function.expressions.get_span(e))
                ));
            }
        }
    }
    Ok(())
}

/// Refuses a value larger than `MAX_VARIABLE_BYTES` anywhere in the effect's own functions: an argument, a result, a
/// `let` or any expression, as variables are in `rules`.
fn sizes(
    names: &Names,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    at: &impl Fn(naga::Span) -> String,
) -> Result<(), String> {
    let ctx = module.to_ctx();
    let big = |inner: &TypeInner| inner.size(ctx) > MAX_VARIABLE_BYTES;
    let refused = |span| Err(format!("{}a value takes at most {MAX_VARIABLE_BYTES} bytes", at(span)));
    for (h, function) in module.functions.iter() {
        if names.contains(function.name.as_deref().unwrap_or_default()) {
            continue;
        }
        let ends = function.arguments.iter().map(|a| a.ty).chain(function.result.as_ref().map(|r| r.ty));
        if ends.into_iter().any(|ty| big(&module.types[ty].inner)) {
            return refused(module.functions.get_span(h));
        }
        for (e, _) in function.expressions.iter() {
            if big(info[h][e].ty.inner_with(&module.types)) {
                return refused(function.expressions.get_span(e));
            }
        }
    }
    Ok(())
}

/// The message at the first of its places in the effect's file. One only in Nuzky's part of the shader means the
/// effect is missing or takes a name of Nuzky's.
fn located(full: &str, source_len: usize, spans: impl Iterator<Item = naga::Span>, message: &str) -> String {
    match spans.map(|span| at(full, source_len, span)).find(|place| !place.is_empty()) {
        Some(place) => format!("{place}{message}"),
        None => format!(
            "{message} (an effect is fn effect(p: Pixel) -> vec4<f32> and the functions it calls; Pixel and names starting with nuzky_ are Nuzky's)"
        ),
    }
}

/// Refuses a constant or variable the file names with `nuzky_`, which naga may fold away before `rules` sees it.
fn reserved_names(source: &str) -> Result<(), String> {
    let mut code = source.as_bytes().to_vec();
    // Comments become spaces, so offsets and lines stay the file's.
    let mut i = 0;
    let mut depth = 0;
    while i < code.len() {
        if depth == 0 && code[i..].starts_with(b"//") {
            while i < code.len() && code[i] != b'\n' {
                code[i] = b' ';
                i += 1;
            }
        } else if code[i..].starts_with(b"/*") {
            depth += 1;
            code[i..i + 2].fill(b' ');
            i += 2;
        } else if depth > 0 && code[i..].starts_with(b"*/") {
            depth -= 1;
            code[i..i + 2].fill(b' ');
            i += 2;
        } else {
            if depth > 0 && code[i] != b'\n' {
                code[i] = b' ';
            }
            i += 1;
        }
    }
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if word(code[i]) {
            let start = i;
            while i < code.len() && word(code[i]) {
                i += 1;
            }
            tokens.push((start, &code[start..i]));
        } else {
            if !code[i].is_ascii_whitespace() {
                tokens.push((i, &code[i..i + 1]));
            }
            i += 1;
        }
    }
    let mut k = 0;
    while k + 1 < tokens.len() {
        let mut next = k + 1;
        if tokens[k].1 == b"var" && tokens[next].1 == b"<" {
            while next < tokens.len() && tokens[next].1 != b">" {
                next += 1;
            }
            next += 1;
        }
        let declares = matches!(tokens[k].1, b"const" | b"override" | b"alias" | b"let" | b"var");
        if let Some(&(at, name)) = tokens.get(next).filter(|(_, name)| declares && name.starts_with(b"nuzky_")) {
            let line = source[..at].matches('\n').count() + 1;
            let column = at - source[..at].rfind('\n').map_or(0, |n| n + 1) + 1;
            return Err(format!(
                "{line}:{column}: names starting with nuzky_ are Nuzky's; rename {}",
                String::from_utf8_lossy(name)
            ));
        }
        k += 1;
    }
    Ok(())
}

fn rules(kind: EffectKind, module: &naga::Module, full: &str, source_len: usize) -> Result<(), String> {
    let names = nuzky_names(kind);
    let at = |span| at(full, source_len, span);
    let mut entry_points: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
    entry_points.sort_unstable();
    if entry_points != ["nuzky_fs", "nuzky_vs"] {
        return Err("an effect has no entry points of its own: write fn effect(p: Pixel) -> vec4<f32>".into());
    }
    if let Some((h, _)) = module.overrides.iter().next() {
        return Err(format!("{}override constants are not allowed", at(module.overrides.get_span(h))));
    }
    for (name, item) in declared(module) {
        if name.starts_with("nuzky_") && !names.contains(name) {
            let span = match item {
                Item::Function(h) => module.functions.get_span(h),
                Item::Other(span) => span,
            };
            return Err(format!("{}names starting with nuzky_ are Nuzky's; rename {name}", at(span)));
        }
    }
    let ctx = module.to_ctx();
    for (h, global) in module.global_variables.iter() {
        if names.contains(global.name.as_deref().unwrap_or_default()) {
            continue;
        }
        let span = module.global_variables.get_span(h);
        if global.space != AddressSpace::Private {
            return Err(format!("{}an effect reads no buffers or textures; only var<private> globals", at(span)));
        }
        if module.types[global.ty].inner.size(ctx) > MAX_VARIABLE_BYTES {
            return Err(format!("{}a variable takes at most {MAX_VARIABLE_BYTES} bytes", at(span)));
        }
    }
    let pixel = module.types.iter().find(|(_, t)| t.name.as_deref() == Some("Pixel")).map(|(h, _)| h);
    let mut effect = None;
    // Callees come before their callers in the arena, so each function's cost is known when a caller needs it.
    let mut cost: HashMap<Handle<naga::Function>, (usize, usize)> = HashMap::new();
    for (h, function) in module.functions.iter() {
        let name = function.name.as_deref().unwrap_or_default();
        let ours = names.contains(name);
        if !ours {
            for (_, local) in function.local_variables.iter() {
                if module.types[local.ty].inner.size(ctx) > MAX_VARIABLE_BYTES {
                    return Err(format!(
                        "{}a variable takes at most {MAX_VARIABLE_BYTES} bytes",
                        at(module.functions.get_span(h))
                    ));
                }
            }
            for (e, expression) in function.expressions.iter() {
                let forbidden = forbidden_expression(module, expression);
                if let Some(what) = forbidden {
                    return Err(format!("{}an effect cannot use {what}", at(function.expressions.get_span(e))));
                }
            }
            let helper = |callee: Handle<naga::Function>| {
                let name = module.functions[callee].name.as_deref().unwrap_or_default();
                !names.contains(name) || kind.may_call(name)
            };
            statements(&function.body, &at, &helper)?;
            if name == kind.function() {
                effect = Some((h, function));
            }
        }
        let mut total = (function.expressions.len(), usize::from(kind.sources().contains(&name)));
        calls(&function.body, &mut |callee| {
            let (expressions, reads) = cost.get(&callee).copied().unwrap_or_default();
            total = (total.0.saturating_add(expressions), total.1.saturating_add(reads));
        });
        cost.insert(h, total);
    }
    let (h, function) = effect.ok_or("needs fn effect(p: Pixel) -> vec4<f32>")?;
    let span = module.functions.get_span(h);
    let vec4 = |ty: Handle<naga::Type>| {
        matches!(module.types[ty].inner, TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar::F32 })
    };
    if function.arguments.len() != 1
        || Some(function.arguments[0].ty) != pixel
        || !function.result.as_ref().is_some_and(|r| vec4(r.ty))
    {
        return Err(format!("{}effect must be fn effect(p: Pixel) -> vec4<f32>", at(span)));
    }
    let (expressions, reads) = cost[&h];
    if reads > MAX_SOURCE_READS {
        return Err(format!(
            "{}effect reads the picture {reads} times per pixel through nuzky_source; at most {MAX_SOURCE_READS}",
            at(span)
        ));
    }
    if expressions > MAX_EXPRESSIONS {
        return Err(format!(
            "{}effect takes {expressions} operations per pixel with what it calls; at most {MAX_EXPRESSIONS}",
            at(span)
        ));
    }
    Ok(())
}

/// What agent-written code reads or does that it may not, if this expression does.
fn forbidden_expression(module: &naga::Module, expression: &Expression) -> Option<&'static str> {
    match expression {
        Expression::ImageSample { .. } | Expression::ImageLoad { .. } | Expression::ImageQuery { .. } => {
            Some("textures; read the picture with nuzky_source(uv)")
        }
        Expression::GlobalVariable(g) if module.global_variables[*g].space != AddressSpace::Private => {
            Some("Nuzky's texture or settings; read the picture with nuzky_source(uv)")
        }
        Expression::Derivative { .. } => Some("derivatives, which differ between GPUs"),
        Expression::Literal(_)
        | Expression::Constant(_)
        | Expression::ZeroValue(_)
        | Expression::Compose { .. }
        | Expression::Access { .. }
        | Expression::AccessIndex { .. }
        | Expression::Splat { .. }
        | Expression::Swizzle { .. }
        | Expression::FunctionArgument(_)
        | Expression::GlobalVariable(_)
        | Expression::LocalVariable(_)
        | Expression::Load { .. }
        | Expression::Unary { .. }
        | Expression::Binary { .. }
        | Expression::Select { .. }
        | Expression::Relational { .. }
        | Expression::Math { .. }
        | Expression::As { .. }
        | Expression::CallResult(_) => None,
        _ => Some("this operation"),
    }
}

/// `callable` says whether a function may be called from the effect's code.
fn statements(
    block: &naga::Block,
    at: &impl Fn(naga::Span) -> String,
    callable: &impl Fn(Handle<naga::Function>) -> bool,
) -> Result<(), String> {
    for (statement, span) in block.span_iter() {
        let forbidden = match statement {
            Statement::Block(inner) => {
                statements(inner, at, callable)?;
                None
            }
            Statement::If { accept, reject, .. } => {
                statements(accept, at, callable)?;
                statements(reject, at, callable)?;
                None
            }
            Statement::Switch { cases, .. } => {
                for case in cases {
                    statements(&case.body, at, callable)?;
                }
                None
            }
            Statement::Call { function, .. } if !callable(*function) => Some(
                "Nuzky's own parts; of its functions call only nuzky_source, nuzky_hash, nuzky_random and nuzky_noise",
            ),
            Statement::Loop { .. } | Statement::Continue => {
                Some("loops; write each step out, or call a function for it")
            }
            Statement::Kill => Some("discard; return a transparent colour instead"),
            Statement::Emit(_)
            | Statement::Break
            | Statement::Return { .. }
            | Statement::Store { .. }
            | Statement::Call { .. } => None,
            _ => Some("barriers, atomics or writes to textures"),
        };
        if let Some(what) = forbidden {
            return Err(format!("{}an effect cannot use {what}", at(*span)));
        }
    }
    Ok(())
}

fn calls(block: &naga::Block, each: &mut impl FnMut(Handle<naga::Function>)) {
    for statement in block.iter() {
        match statement {
            Statement::Call { function, .. } => each(*function),
            Statement::Block(inner) => calls(inner, each),
            Statement::If { accept, reject, .. } => {
                calls(accept, each);
                calls(reject, each);
            }
            Statement::Switch { cases, .. } => cases.iter().for_each(|case| calls(&case.body, each)),
            Statement::Loop { body, continuing, .. } => {
                calls(body, each);
                calls(continuing, each);
            }
            _ => {}
        }
    }
}

/// An installed effect ready to draw.
#[derive(Debug)]
pub struct Loaded {
    pub def: EffectDef,
    /// The hash of its shader: the key of its pipeline and of its place on the broken list.
    pub key: u64,
    pub shader: Arc<str>,
    /// The version of its plugin; `None` for one built into Nuzky.
    pub version: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Lookup {
    Ready(Arc<Loaded>),
    /// The plugin, the effect in its manifest, or its file is not there.
    Missing,
    /// It is there but does not load or draw; why, naming the file.
    Broken(String),
    /// The preview and other pictures nobody keeps go without it, as the GPU did not finish it in time or stopped; why.
    /// An export still draws it.
    Slow(Arc<Loaded>, String),
}

type Stamp = Vec<Option<(SystemTime, u64)>>;

/// Effects as last read, with the times and sizes of their files, so a change to a plugin is read again.
type Library = HashMap<(PathBuf, String, String), (Stamp, Lookup)>;
static LIBRARY: LazyLock<Mutex<Library>> = LazyLock::new(Mutex::default);
/// Effects that do not build or that an export gave up on in this process, by key, with why.
static BROKEN: LazyLock<Mutex<HashMap<u64, String>>> = LazyLock::new(Mutex::default);
/// Effects that timed out or lost the GPU anywhere but in an export, by key, with why.
static SLOW: LazyLock<Mutex<HashMap<u64, String>>> = LazyLock::new(Mutex::default);

/// The plugin id of the effects built into Nuzky, which no plugin of the user's may take.
pub const BUILT_IN: &str = "nuzky";
/// The built-in effects' definitions, shared with the app (`src/lib/plugins.ts`).
pub const BUILT_IN_MANIFEST: &str = include_str!("../../../assets/effects/effects.json");
const BUILT_IN_SOURCES: [(&str, &str); 17] = [
    ("blur", include_str!("../../../assets/effects/blur.wgsl")),
    ("zoom-blur", include_str!("../../../assets/effects/zoom-blur.wgsl")),
    ("shake", include_str!("../../../assets/effects/shake.wgsl")),
    ("glitch", include_str!("../../../assets/effects/glitch.wgsl")),
    ("rgb-split", include_str!("../../../assets/effects/rgb-split.wgsl")),
    ("pixelate", include_str!("../../../assets/effects/pixelate.wgsl")),
    ("grain", include_str!("../../../assets/effects/grain.wgsl")),
    ("flash", include_str!("../../../assets/effects/flash.wgsl")),
    ("punch", include_str!("../../../assets/effects/punch.wgsl")),
    ("light-leak", include_str!("../../../assets/effects/light-leak.wgsl")),
    ("vhs", include_str!("../../../assets/effects/vhs.wgsl")),
    ("old-film", include_str!("../../../assets/effects/old-film.wgsl")),
    ("glow", include_str!("../../../assets/effects/glow.wgsl")),
    ("focus", include_str!("../../../assets/effects/focus.wgsl")),
    ("fisheye", include_str!("../../../assets/effects/fisheye.wgsl")),
    ("mirror", include_str!("../../../assets/effects/mirror.wgsl")),
    ("halftone", include_str!("../../../assets/effects/halftone.wgsl")),
];
/// What transitions draw, by how far each has got and for a glitch how strong it is; not effects for a clip, so no
/// list offers them.
const TRANSITION_SOURCES: [(&str, &str); 4] = [
    ("mosaic", include_str!("../../../assets/effects/mosaic.wgsl")),
    ("film-burn", include_str!("../../../assets/effects/film-burn.wgsl")),
    ("whip", include_str!("../../../assets/effects/whip.wgsl")),
    ("glitch-cut", include_str!("../../../assets/effects/glitch.wgsl")),
];

static BUILT_INS: LazyLock<Vec<Arc<Loaded>>> = LazyLock::new(|| {
    let defs: Vec<EffectDef> = serde_json::from_str(BUILT_IN_MANIFEST).expect("the built-in effects parse");
    defs.into_iter()
        .map(|def| {
            let (_, source) =
                BUILT_IN_SOURCES.iter().find(|(id, _)| *id == def.id).expect("a built-in effect's shader");
            let shader = shader(def.kind, source);
            built_in_effect(def, shader)
        })
        .collect()
});

static TRANSITIONS: LazyLock<Vec<Arc<Loaded>>> = LazyLock::new(|| {
    let progress = EffectParam::Number {
        id: "progress".into(),
        label: "Progress".into(),
        min: 0.0,
        max: 1.0,
        step: 0.01,
        default: 0.0,
        unit: None,
    };
    let def = |id: &str| EffectDef {
        id: id.into(),
        name: id.into(),
        kind: EffectKind::Effect,
        params: vec![progress.clone()],
    };
    TRANSITION_SOURCES.iter().map(|(id, source)| built_in_effect(def(id), transition_shader(source))).collect()
});

fn built_in_effect(def: EffectDef, shader: String) -> Arc<Loaded> {
    let shader: Arc<str> = shader.into();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (BUILT_IN, def.id.as_str(), &*shader).hash(&mut hasher);
    Arc::new(Loaded { def, key: hasher.finish(), shader, version: None })
}

/// The effects built into Nuzky, in the order the app lists them.
pub fn built_in() -> impl Iterator<Item = &'static EffectDef> {
    BUILT_INS.iter().map(|loaded| &loaded.def)
}

/// The effect a clip names: one built into Nuzky, or one of the plugins under `dir`; `None` when it names a plugin
/// and there is no plugins folder.
pub fn find(dir: Option<&Path>, plugin: &str, effect: &str) -> Option<Lookup> {
    if plugin != BUILT_IN {
        return dir.map(|dir| lookup(dir, plugin, effect));
    }
    let Some(loaded) = BUILT_INS.iter().chain(&*TRANSITIONS).find(|loaded| loaded.def.id == effect) else {
        return Some(Lookup::Missing);
    };
    Some(as_it_drew(loaded.clone()))
}

fn as_it_drew(loaded: Arc<Loaded>) -> Lookup {
    match (broken(loaded.key), slow(loaded.key)) {
        (Some(why), _) => Lookup::Broken(why),
        (None, Some(why)) => Lookup::Slow(loaded, why),
        (None, None) => Lookup::Ready(loaded),
    }
}

/// `find` for a place that takes a transition, or one that takes anything but.
pub fn find_for(dir: Option<&Path>, effect: &Effect, transition: bool) -> Option<Lookup> {
    match find(dir, &effect.plugin, &effect.effect) {
        Some(Lookup::Ready(loaded) | Lookup::Slow(loaded, _))
            if (loaded.def.kind == EffectKind::Transition) != transition =>
        {
            let (is, wanted) =
                if transition { ("not a transition", "a cut") } else { ("a transition", "a clip's effects") };
            Some(Lookup::Broken(format!("effects/{}.wgsl: it is {is}, so it cannot be {wanted}", effect.effect)))
        }
        found => found,
    }
}

/// The folder of the user's plugins in Nuzky's data.
pub fn plugins_dir() -> Option<PathBuf> {
    crate::data_dir().map(|dir| dir.join("plugins"))
}

/// The effect as installed under `dir` now, and whether it drew in this process.
pub fn lookup(dir: &Path, plugin: &str, effect: &str) -> Lookup {
    if !is_id(plugin) || !is_id(effect) {
        return Lookup::Missing;
    }
    let folder = dir.join(plugin);
    let files = [folder.clone(), folder.join("plugin.json"), folder.join("effects"), effect_file(&folder, effect)];
    let stamp: Stamp = files
        .iter()
        .map(|file| {
            let meta = std::fs::symlink_metadata(file).ok()?;
            Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len()))
        })
        .collect();
    let key = (dir.to_path_buf(), plugin.to_owned(), effect.to_owned());
    let cached = LIBRARY.lock().unwrap().get(&key).filter(|(s, _)| *s == stamp).map(|(_, lookup)| lookup.clone());
    let lookup = cached.unwrap_or_else(|| {
        let lookup = load(&folder, plugin, effect);
        LIBRARY.lock().unwrap().insert(key, (stamp, lookup.clone()));
        lookup
    });
    match lookup {
        Lookup::Ready(loaded) => as_it_drew(loaded),
        other => other,
    }
}

fn effect_file(folder: &Path, effect: &str) -> PathBuf {
    folder.join("effects").join(format!("{effect}.wgsl"))
}

/// A plugin's own file; a link is refused, as for its script.
fn read(path: &Path, max: u64) -> Result<String, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| "missing".to_owned())?;
    if !meta.is_file() {
        return Err("not a plain file".into());
    }
    if meta.len() > max {
        return Err(format!("larger than {} KB", max >> 10));
    }
    std::fs::read_to_string(path).map_err(|_| "unreadable".into())
}

/// The plugin's version and the effects its manifest declares, checked.
fn manifest_effects(folder: &Path) -> Result<(String, Vec<EffectDef>), String> {
    let text = read(&folder.join("plugin.json"), MAX_MANIFEST_BYTES).map_err(|e| format!("plugin.json: {e}"))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("plugin.json: {e}"))?;
    let api = value.get("nuzkyPlugin").and_then(serde_json::Value::as_u64);
    if !api.is_some_and(|api| (2..=API).contains(&api)) {
        return Err("plugin.json: made for another version of Nuzky".into());
    }
    let effects = match value.get("effects") {
        None => Vec::new(),
        Some(effects) => Vec::<EffectDef>::deserialize(effects).map_err(|e| format!("plugin.json: effects: {e}"))?,
    };
    if effects.len() > MAX_PLUGIN_EFFECTS {
        return Err(format!("plugin.json: at most {MAX_PLUGIN_EFFECTS} effects"));
    }
    check_defs(&effects).map_err(|e| format!("plugin.json: {e}"))?;
    let version = value.get("version").and_then(serde_json::Value::as_str).unwrap_or_default();
    Ok((version.to_owned(), effects))
}

fn load(folder: &Path, plugin: &str, effect: &str) -> Lookup {
    if !std::fs::symlink_metadata(folder).is_ok_and(|meta| meta.is_dir()) {
        return Lookup::Missing;
    }
    let (version, defs) = match manifest_effects(folder) {
        Ok(found) => found,
        Err(why) => return Lookup::Broken(why),
    };
    let Some(def) = defs.into_iter().find(|def| def.id == effect) else { return Lookup::Missing };
    let file = format!("effects/{effect}.wgsl");
    if !std::fs::symlink_metadata(folder.join("effects")).is_ok_and(|meta| meta.is_dir()) {
        return Lookup::Broken(format!("{file}: missing"));
    }
    let source = match read(&effect_file(folder, effect), MAX_SOURCE_BYTES) {
        Ok(source) => source,
        Err(why) => return Lookup::Broken(format!("{file}: {why}")),
    };
    if let Err(why) = check(def.kind, &source) {
        let separator = if why.starts_with(|c: char| c.is_ascii_digit()) { ":" } else { ": " };
        return Lookup::Broken(format!("{file}{separator}{why}"));
    }
    let shader: Arc<str> = shader(def.kind, &source).into();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (plugin, effect, &*shader).hash(&mut hasher);
    Lookup::Ready(Arc::new(Loaded { def, key: hasher.finish(), shader, version: Some(version) }))
}

/// Why an effect stopped drawing in this process, if it did.
pub(crate) fn broken(key: u64) -> Option<String> {
    BROKEN.lock().unwrap().get(&key).cloned()
}

/// Keeps an effect from drawing again in this process, in every renderer.
pub fn mark_broken(key: u64, why: &str) {
    if let std::collections::hash_map::Entry::Vacant(entry) = BROKEN.lock().unwrap().entry(key) {
        log::error!("A plugin effect stopped drawing: {why}");
        entry.insert(why.to_owned());
    }
}

/// Why the preview goes without an effect in this process, if it does.
pub(crate) fn slow(key: u64) -> Option<String> {
    SLOW.lock().unwrap().get(&key).cloned()
}

/// Keeps an effect from drawing again in this process anywhere but in an export.
pub fn mark_slow(key: u64, why: &str) {
    if let std::collections::hash_map::Entry::Vacant(entry) = SLOW.lock().unwrap().entry(key) {
        log::warn!("An effect is left to the export: {why}");
        entry.insert(why.to_owned());
    }
}

/// An effect on the project's clips or a transition between them that this computer draws without, and why, or one it
/// draws in another version than the project was made with.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectIssue {
    pub plugin: String,
    pub effect: String,
    pub name: String,
    /// The version of its plugin the project was made with; empty when the project does not say.
    pub version: String,
    /// It stands between two clips; without it their cut has the plain transition the project names beside it.
    pub transition: bool,
    /// It is one of Nuzky's own that this Nuzky does not have, so only a newer one draws it.
    pub newer: bool,
    /// What is wrong with an installed effect; `None` when it is not installed.
    pub broken: Option<String>,
    /// Why the preview goes without an effect that an export still draws.
    pub slow: Option<String>,
    /// The version installed here, when it is another one. The effect draws, but may look different.
    pub installed: Option<String>,
    pub clip_ids: Vec<String>,
    /// `sentence`, for the app.
    pub message: String,
}

impl EffectIssue {
    /// One sentence for the user.
    pub fn sentence(&self) -> String {
        let name = &self.name;
        if let Some(installed) = &self.installed {
            let version = &self.version;
            return format!(
                "{name} may look different here: the project was made with version {version}, and {installed} is installed."
            );
        }
        if let Some(why) = &self.slow {
            return format!(
                "{name} is too slow for the preview on this computer, so the preview goes without it; an export still draws it: {why}"
            );
        }
        let without =
            if self.transition { "its cut has a plain transition instead" } else { "the clip is drawn without it" };
        match &self.broken {
            None if self.newer => format!("{name} needs a newer Nuzky, so {without}. Update Nuzky to see it."),
            None => format!("{name} is not installed on this computer, so {without}."),
            Some(why) => format!("{name} has an error, so {without}: {why}"),
        }
    }
}

/// The effects of the project as they are drawn, each with its clip and whether it is the transition into it.
fn used(project: &Project) -> impl Iterator<Item = (&Clip, &Effect, bool)> {
    project.tracks.iter().flat_map(|t| &t.clips).flat_map(|clip| {
        let look = clip.transition_in.as_ref().and_then(|t| t.look.as_ref());
        let effects = clip.effects.iter().take(crate::model::MAX_CLIP_EFFECTS);
        effects.map(move |e| (clip, e, false)).chain(look.map(|e| (clip, e, true)))
    })
}

/// Every effect and transition of the project that is not installed, does not draw or is installed in another version,
/// in the order the clips come.
pub fn issues(project: &Project) -> Vec<EffectIssue> {
    issues_in(project, plugins_dir().as_deref())
}

pub fn issues_in(project: &Project, dir: Option<&Path>) -> Vec<EffectIssue> {
    let mut out: Vec<EffectIssue> = Vec::new();
    for (clip, effect, transition) in used(project) {
        let mut slow = None;
        let (broken, installed) = match find_for(dir, effect, transition) {
            Some(Lookup::Ready(loaded)) => match &loaded.version {
                Some(installed) if !effect.version.is_empty() && *installed != effect.version => {
                    (None, Some(installed.clone()))
                }
                _ => continue,
            },
            None | Some(Lookup::Missing) => (None, None),
            Some(Lookup::Broken(why)) => (Some(why), None),
            Some(Lookup::Slow(_, why)) => {
                slow = Some(why);
                (None, None)
            }
        };
        let same = |i: &&mut EffectIssue| {
            (&i.plugin, &i.effect, i.transition) == (&effect.plugin, &effect.effect, transition)
                && (installed.is_none() || i.version == effect.version)
        };
        match out.iter_mut().find(same) {
            Some(issue) => {
                if !issue.clip_ids.contains(&clip.id) {
                    issue.clip_ids.push(clip.id.clone());
                }
            }
            None => out.push(EffectIssue {
                plugin: effect.plugin.clone(),
                effect: effect.effect.clone(),
                name: display_name(effect),
                version: effect.version.clone(),
                transition,
                newer: broken.is_none() && slow.is_none() && installed.is_none() && effect.plugin == BUILT_IN,
                broken,
                slow,
                installed,
                clip_ids: vec![clip.id.clone()],
                message: String::new(),
            }),
        }
    }
    for issue in &mut out {
        issue.message = issue.sentence();
    }
    out
}

/// How the project's effects draw on this computer now: the shader and settings of each one installed, and why each
/// other one is left out. A picture of the project kept for later, such as a poster, is stale when it changes.
pub fn stamp(project: &Project) -> String {
    let dir = plugins_dir();
    let mut out = String::new();
    for (_, effect, transition) in used(project) {
        let state = match find_for(dir.as_deref(), effect, transition) {
            Some(Lookup::Ready(loaded)) => {
                format!("{:016x}{}", loaded.key, serde_json::to_string(&loaded.def).unwrap_or_default())
            }
            Some(Lookup::Broken(why)) => format!("broken {why}"),
            Some(Lookup::Slow(_, why)) => format!("slow {why}"),
            None | Some(Lookup::Missing) => "missing".into(),
        };
        out += &format!("{}/{}: {state}\n", effect.plugin, effect.effect);
    }
    out
}

/// "Exported without VHS: it isn't installed on this computer.", from the names an export was drawn without and
/// the project's `issues`; a name they no longer list failed while it drew.
pub fn exported_without(names: &[String], issues: &[EffectIssue]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let all: Vec<&String> = names.iter().collect();
    let absent = |name: &String| {
        issues.iter().find(|i| &i.name == name && i.broken.is_none() && i.slow.is_none() && i.installed.is_none())
    };
    let (absent_ones, broken): (Vec<&String>, Vec<&String>) = names.iter().partition(|name| absent(name).is_some());
    let (newer, missing): (Vec<&String>, Vec<&String>) =
        absent_ones.into_iter().partition(|name| absent(name).is_some_and(|i| i.newer));
    let reasons: Vec<(Vec<&String>, &str)> = [
        (missing, "isn't installed on this computer", "aren't installed on this computer"),
        (newer, "needs a newer Nuzky", "need a newer Nuzky"),
        (broken, "has an error", "have errors"),
    ]
    .into_iter()
    .filter(|(names, ..)| !names.is_empty())
    .map(|(names, one, more)| if names.len() == 1 { (names, one) } else { (names, more) })
    .collect();
    let why = match &reasons[..] {
        [(names, why)] => format!("{} {why}", if names.len() == 1 { "it" } else { "they" }),
        several => {
            several.iter().map(|(names, why)| format!("{} {why}", listed(names))).collect::<Vec<_>>().join(", and ")
        }
    };
    format!("Exported without {}: {why}.", listed(&all))
}

/// What an export of `project` says it was drawn without, if anything: the effects `names` and the LUTs of what it has
/// `shown` that are not here.
pub fn left_out(project: &Project, shown: &Project, names: &[String]) -> Option<String> {
    let luts = crate::color::missing_luts(shown, crate::color::luts_dir().as_deref());
    let said = [
        (!names.is_empty()).then(|| exported_without(names, &issues(project))),
        (!luts.is_empty()).then(|| crate::color::exported_without_luts(&luts)),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// "VHS, Glitch and Grain".
pub fn listed(names: &[impl AsRef<str>]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => {
            format!("{} and {}", rest.iter().map(AsRef::as_ref).collect::<Vec<&str>>().join(", "), last.as_ref())
        }
    }
}

/// What to call an effect in a message.
pub fn display_name(effect: &Effect) -> String {
    if short(&effect.name, 40) { effect.name.clone() } else { effect.effect.clone() }
}

/// A clip's seed: the same for the clip wherever it is drawn, different for another clip.
pub fn seed(clip_id: &str) -> u32 {
    // FNV-1a, fixed so a seed never changes between versions or computers.
    clip_id.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "fn effect(p: Pixel) -> vec4<f32> {\n    return vec4<f32>(1.0 - p.color.rgb, p.color.a);\n}\n";

    fn error(source: &str) -> String {
        check(EffectKind::Effect, source).expect_err("the effect should be refused")
    }

    #[test]
    fn the_built_in_effects_pass_the_checks_of_plugin_effects() {
        let defs: Vec<EffectDef> = serde_json::from_str(BUILT_IN_MANIFEST).unwrap();
        check_defs(&defs).unwrap();
        assert_eq!(defs.len(), BUILT_IN_SOURCES.len());
        for (id, source) in BUILT_IN_SOURCES {
            assert!(defs.iter().any(|def| def.id == id), "{id} is in effects.json");
            check(EffectKind::Effect, source).unwrap_or_else(|why| panic!("{id}.wgsl: {why}"));
            assert!(matches!(find(None, BUILT_IN, id), Some(Lookup::Ready(_))), "{id} draws without a plugins folder");
        }
        assert_eq!(
            built_in().map(|def| def.id.as_str()).collect::<Vec<_>>(),
            defs.iter().map(|d| d.id.as_str()).collect::<Vec<_>>()
        );
        assert!(matches!(find(None, BUILT_IN, "from-a-newer-nuzky"), Some(Lookup::Missing)));
        for (id, source) in TRANSITION_SOURCES {
            check(EffectKind::Effect, source).unwrap_or_else(|why| panic!("{id}.wgsl: {why}"));
            assert!(matches!(find(None, BUILT_IN, id), Some(Lookup::Ready(_))));
            assert!(built_in().all(|def| def.id != id), "no list offers what only a transition draws");
        }
        assert!(find(None, "vhs", "vhs").is_none());
    }

    #[test]
    fn loops_are_refused() {
        let e = error(
            "fn effect(p: Pixel) -> vec4<f32> {\n    var c = p.color;\n    for (var i = 0; i < 4; i++) { c *= 0.9; }\n    return c;\n}\n",
        );
        assert!(e.starts_with("3:") && e.contains("loops"), "{e}");
        assert!(error("fn effect(p: Pixel) -> vec4<f32> {\n  loop { break; }\n  return p.color;\n}").contains("loops"));
        assert!(
            error("fn effect(p: Pixel) -> vec4<f32> {\n  var i = 0;\n  while i < 3 { i++; }\n  return p.color;\n}")
                .contains("loops")
        );
    }

    #[test]
    fn globals_other_than_private_and_resources_are_refused() {
        for global in [
            "@group(0) @binding(2) var<uniform> mine: vec4<f32>;",
            "@group(1) @binding(0) var<storage, read> data: array<f32>;",
            "var<workgroup> shared_data: array<f32, 4>;",
            "@group(0) @binding(3) var other: texture_2d<f32>;",
        ] {
            let e = error(&format!("{global}\n{OK}"));
            assert!(
                e.contains("only var<private>") || e.contains("Capabilit") || e.contains("workgroup"),
                "{global}: {e}"
            );
        }
        let e = error(
            "@group(0) @binding(2) var<uniform> mine: vec4<f32>;\nfn effect(p: Pixel) -> vec4<f32> { return mine; }",
        );
        assert!(e.starts_with("1:"), "{e}");
    }

    #[test]
    fn overrides_and_entry_points_are_refused() {
        assert!(error(&format!("override strength: f32 = 1.0;\n{OK}")).contains("override"));
        let e = error(&format!("@fragment fn main() -> @location(0) vec4<f32> {{ return vec4<f32>(1.0); }}\n{OK}"));
        assert!(e.contains("entry points"), "{e}");
    }

    #[test]
    fn textures_barriers_atomics_and_derivatives_are_refused() {
        let texture =
            error("fn effect(p: Pixel) -> vec4<f32> {\n    return textureLoad(nuzky_tex, vec2<i32>(0), 0);\n}\n");
        assert!(texture.starts_with("2:") && texture.contains("nuzky_source(uv)"), "{texture}");
        let uniform = error("fn effect(p: Pixel) -> vec4<f32> {\n    return nuzky_effect.info;\n}\n");
        assert!(uniform.starts_with("2:") && uniform.contains("Nuzky's texture or settings"), "{uniform}");
        assert!(
            error("fn effect(p: Pixel) -> vec4<f32> {\n    return p.color * dpdx(p.uv.x);\n}\n")
                .contains("derivatives")
        );
        assert!(
            !error("fn effect(p: Pixel) -> vec4<f32> {\n    workgroupBarrier();\n    return p.color;\n}\n").is_empty()
        );
        assert!(
            error("fn effect(p: Pixel) -> vec4<f32> {\n    if p.uv.x > 0.5 { discard; }\n    return p.color;\n}\n")
                .contains("discard")
        );
    }

    #[test]
    fn cost_bounds_cover_what_the_effect_calls() {
        let reads = |n: usize| {
            let taps: Vec<String> =
                (0..n).map(|i| format!("nuzky_source(p.uv + vec2<f32>({i}.0 * 0.001, 0.0))")).collect();
            format!("fn effect(p: Pixel) -> vec4<f32> {{\n    return ({}) / {n}.0;\n}}\n", taps.join(" + "))
        };
        check(EffectKind::Effect, &reads(16)).unwrap();
        assert!(error(&reads(17)).contains("17 times"), "{}", error(&reads(17)));
        // Reads hidden in a helper count once per call.
        let helper = "fn tap(uv: vec2<f32>) -> vec4<f32> { return nuzky_source(uv) + nuzky_source(uv.yx); }\n\
            fn effect(p: Pixel) -> vec4<f32> {\n    return tap(p.uv) + tap(p.uv * 0.5) + tap(p.uv * 0.25) + tap(p.uv * 0.1) + tap(p.uv * 0.2) + tap(p.uv * 0.3) + tap(p.uv * 0.4) + tap(p.uv * 0.6) + tap(p.uv * 0.7);\n}\n";
        assert!(error(helper).contains("18 times"), "{}", error(helper));
        let mut heavy = String::from("fn step(x: f32) -> f32 { return ");
        heavy += &(0..200).map(|i| format!("sin(x * {i}.0)")).collect::<Vec<_>>().join(" + ");
        heavy += "; }\nfn effect(p: Pixel) -> vec4<f32> {\n    return vec4<f32>(";
        heavy += &(0..12).map(|_| "step(p.uv.x)").collect::<Vec<_>>().join(" + ");
        heavy += ");\n}\n";
        assert!(error(&heavy).contains("operations per pixel"), "{}", error(&heavy));
    }

    #[test]
    fn a_transition_reads_both_pictures_and_a_colour_only_its_own_pixel() {
        let cross = "fn transition(p: Pixel) -> vec4<f32> {\n    return mix(nuzky_from(p.uv), nuzky_to(p.uv), p.progress);\n}\n";
        check(EffectKind::Transition, cross).unwrap();
        check(EffectKind::Color, OK).unwrap();
        let why = check(EffectKind::Transition, OK).unwrap_err();
        assert!(why.contains("fn transition(p: Pixel)") || why.contains("color"), "{why}");
        let looped = cross.replace("return", "for (var i = 0; i < 2; i++) {}\n    return");
        assert!(check(EffectKind::Transition, &looped).unwrap_err().contains("a transition cannot use loops"));
        let mut many = String::from("fn transition(p: Pixel) -> vec4<f32> {\n    return ");
        many += &(0..17).map(|i| format!("nuzky_to(p.uv * {i}.0)")).collect::<Vec<_>>().join(" + ");
        assert!(check(EffectKind::Transition, &(many + ";\n}\n")).unwrap_err().contains("17 times"));
        let texture = cross.replace("p.progress)", "p.progress) + textureLoad(nuzky_next, vec2<i32>(0), 0)");
        assert!(check(EffectKind::Transition, &texture).unwrap_err().contains("nuzky_from(uv) and nuzky_to(uv)"));
        let reading = "fn effect(p: Pixel) -> vec4<f32> { return nuzky_source(p.uv * 0.5); }";
        let why = check(EffectKind::Color, reading).unwrap_err();
        assert!(why.contains("a colour effect cannot use") && !why.contains("nuzky_source"), "{why}");
    }

    #[test]
    fn big_variables_and_files_are_refused() {
        let e =
            error("fn effect(p: Pixel) -> vec4<f32> {\n    var big: array<vec4<f32>, 512>;\n    return p.color;\n}\n");
        assert!(e.contains("bytes"), "{e}");
        assert!(error(&format!("{OK}//{}", "x".repeat(17 << 10))).contains("16 KB"));
    }

    #[test]
    fn only_the_public_helpers_may_be_called() {
        let taps: Vec<String> = (0..128).map(|i| format!("nuzky_texel(vec2<i32>({i}, 0), vec2<i32>(64))")).collect();
        let texels = format!("fn effect(p: Pixel) -> vec4<f32> {{\n    return ({}) / 128.0;\n}}\n", taps.join(" + "));
        let e = error(&texels);
        assert!(e.starts_with("2:") && e.contains("nuzky_source, nuzky_hash, nuzky_random and nuzky_noise"), "{e}");
        let hidden = "fn tap(p: vec2<i32>) -> vec4<f32> { return nuzky_texel(p, vec2<i32>(8)); }\n\
            fn effect(p: Pixel) -> vec4<f32> { return tap(vec2<i32>(0)); }\n";
        assert!(error(hidden).contains("nuzky_source, nuzky_hash"), "{}", error(hidden));
        assert!(
            error("fn effect(p: Pixel) -> vec4<f32> { return vec4<f32>(nuzky_hdr_to_sdr(p.color.rgb, 2.0), 1.0); }")
                .contains("nuzky_source, nuzky_hash")
        );
    }

    #[test]
    fn every_value_is_bounded_not_only_variables() {
        let passed = "fn first(a: array<f32, 1048576>) -> f32 {\n    return a[0];\n}\n\
            fn effect(p: Pixel) -> vec4<f32> {\n    let a = array<f32, 1048576>();\n    return p.color * first(a);\n}\n";
        let e = error(passed);
        assert!(e.starts_with("1:") && e.contains("1024 bytes"), "{e}");
        let returned = "fn big() -> array<vec4<f32>, 128> {\n    return array<vec4<f32>, 128>();\n}\n\
            fn effect(p: Pixel) -> vec4<f32> {\n    return big()[3] + p.color;\n}\n";
        assert!(error(returned).contains("1024 bytes"), "{}", error(returned));
        let kept =
            "fn effect(p: Pixel) -> vec4<f32> {\n    let a = array<vec4<f32>, 128>();\n    return a[1] + p.color;\n}\n";
        assert!(error(kept).contains("1024 bytes"), "{}", error(kept));
    }

    #[test]
    fn an_export_says_which_effects_are_missing_and_which_have_errors() {
        let issue = |name: &str, broken: Option<&str>| EffectIssue {
            plugin: name.to_lowercase(),
            effect: name.to_lowercase(),
            name: name.into(),
            version: String::new(),
            transition: false,
            newer: name == "Hologram",
            slow: None,
            broken: broken.map(Into::into),
            installed: None,
            clip_ids: vec![],
            message: String::new(),
        };
        let glitch = issue("Glitch", Some("effects/glitch.wgsl: time-out"));
        let issues = [issue("VHS", None), issue("Grain", None), issue("Hologram", None), glitch];
        let said = |names: &[&str]| exported_without(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), &issues);
        assert_eq!(said(&["VHS"]), "Exported without VHS: it isn't installed on this computer.");
        assert_eq!(said(&["VHS", "Grain"]), "Exported without VHS and Grain: they aren't installed on this computer.");
        assert_eq!(said(&["Hologram"]), "Exported without Hologram: it needs a newer Nuzky.");
        assert_eq!(said(&["Glitch"]), "Exported without Glitch: it has an error.");
        // A name the issues no longer list stopped drawing during the export.
        assert_eq!(said(&["Glitch", "Fixed"]), "Exported without Glitch and Fixed: they have errors.");
        assert_eq!(
            said(&["VHS", "Grain", "Glitch"]),
            "Exported without VHS, Grain and Glitch: VHS and Grain aren't installed on this computer, and Glitch has an error."
        );
        assert_eq!(said(&[]), "");
    }

    /// Nobody can install one of Nuzky's own effects, so the project says which Nuzky has it instead.
    #[test]
    fn an_effect_of_a_newer_nuzky_asks_for_an_update_and_a_plugin_s_to_be_installed() {
        let mut project = Project::new("Trip");
        let clip = serde_json::json!({"id": "c", "startUs": 0, "durationUs": 1_000_000,
            "content": {"type": "adjustment"}, "effects": [
                {"plugin": BUILT_IN, "effect": "hologram", "name": "Hologram"},
                {"plugin": "tape", "effect": "vhs", "name": "VHS"}]});
        project.tracks[0].clips.push(serde_json::from_value(clip).unwrap());
        let said: Vec<String> = issues_in(&project, None).iter().map(EffectIssue::sentence).collect();
        assert_eq!(
            said,
            [
                "Hologram needs a newer Nuzky, so the clip is drawn without it. Update Nuzky to see it.",
                "VHS is not installed on this computer, so the clip is drawn without it."
            ]
        );
    }
}
