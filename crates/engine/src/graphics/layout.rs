//! Lays a scene out once per scene, values, cue times and canvas: sizes come from text and containers, motion from
//! keyframes and presets. Drawing a frame only evaluates the motion.

use std::collections::{BTreeMap, HashMap};

use kurbo::{Affine, BezPath, PathEl};
use serde::Deserialize;
use serde_json::Value;

use crate::graphics::anim::{Clock, Dir, Motion, Target, Track, apply_enter, apply_exit, dir, entered, left};
use crate::graphics::depth::{self, Drop};
use crate::graphics::grow::{Axis, Grow, Slot};
use crate::graphics::ink::{self, Block, Print};
use crate::graphics::scene::{
    AnimSpec, ArtboardSpec, BlockSpec, Dim, Pad, Pivot, PresetFull, PresetSpec, PrintSpec, SceneSpec, ShadowSpec,
    SpanMoves, SpanSpec, Theme, parse_node,
};
use crate::graphics::text::{Fonts, Run, Shadow, TextLayout, TextStyle, lay_out};

pub struct Role {
    pub size: f32,
    pub weight: u16,
    pub min: f32,
    pub lines: usize,
    pub tracking: f32,
    pub line_height: f32,
    pub upper: bool,
}

pub const ROLES: &[&str] = &["display", "title", "body", "label"];

pub fn role(name: &str) -> Option<Role> {
    Some(match name {
        "display" => {
            Role { size: 112.0, weight: 800, min: 64.0, lines: 2, tracking: -0.025, line_height: 1.0, upper: false }
        }
        "title" => {
            Role { size: 56.0, weight: 700, min: 36.0, lines: 2, tracking: -0.015, line_height: 1.1, upper: false }
        }
        "body" => {
            Role { size: 36.0, weight: 500, min: 28.0, lines: 3, tracking: -0.005, line_height: 1.28, upper: false }
        }
        "label" => Role { size: 24.0, weight: 650, min: 20.0, lines: 1, tracking: 0.08, line_height: 1.2, upper: true },
        _ => return None,
    })
}

/// How much larger a graphic is drawn on a vertical canvas, where a phone shows the whole frame at the width of a
/// 16:9 video's height and text sized for 16:9 reads small.
pub const VERTICAL_SCALE: f32 = 1.25;

/// Bounds a scene from any file stays within, so it cannot hang a frame or ask for unbounded memory.
const MAX_NODES: usize = 400;
const MAX_DEPTH: usize = 8;
const MAX_TEXT_CHARS: usize = 2000;
const MAX_PATH_BYTES: usize = 32 << 10;
const MAX_KEYS: usize = 64;
const MAX_STROKE: f32 = 100.0;
const MAX_SIDE: f32 = 12_000.0;
/// Rows stop sharing their width again once a scene has laid out this many nodes.
const MAX_BUILDS: usize = 4 * MAX_NODES;
/// Times a scene is laid out again so the texts of a list share one size.
const MAX_LIST_PASSES: usize = 3;
/// How far in u a root may run past the safe area before it is drawn smaller, as a text may run past its width.
const SAFE_SLACK: f32 = 1.0;
/// The most room around the artboard shadows and blur get, in u.
const MAX_MARGIN: f32 = 320.0;

pub fn parse_color(s: &str, theme: &Theme) -> Result<[f32; 4], String> {
    let resolved = match s {
        "text" => theme.text.as_str(),
        "muted" => theme.muted.as_str(),
        "accent" => theme.accent.as_str(),
        "plate" => theme.plate.as_str(),
        "ink" => theme.ink.as_str(),
        "white" => "#FFFFFF",
        "black" => "#000000",
        "transparent" => "#00000000",
        other => other,
    };
    let bad = || format!("bad colour \"{s}\" (use #RRGGBB, #RRGGBBAA or text, muted, accent, plate, ink)");
    let h = resolved.strip_prefix('#').filter(|h| h.is_ascii()).ok_or_else(bad)?;
    let hex = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).map_err(|_| bad());
    let v = match h.len() {
        3 => [hex(0, 1)? * 17, hex(1, 1)? * 17, hex(2, 1)? * 17, 255],
        6 => [hex(0, 2)?, hex(2, 2)?, hex(4, 2)?, 255],
        8 => [hex(0, 2)?, hex(2, 2)?, hex(4, 2)?, hex(6, 2)?],
        _ => return Err(bad()),
    };
    Ok(v.map(|c| c as f32 / 255.0))
}

#[derive(Clone)]
pub struct Poly {
    pub pts: Vec<(f32, f32)>,
    pub cum: Vec<f32>,
    pub closed: bool,
}

#[derive(Clone)]
pub struct ShapeData {
    pub path: BezPath,
    pub fill: Option<[f32; 4]>,
    pub stroke: Option<([f32; 4], f32)>,
    pub dash: Option<[f32; 2]>,
    pub round_cap: bool,
    pub polys: Vec<Poly>,
    pub total: f32,
    pub blend: Blend,
    /// The side the fill thins out towards until nothing of it is left.
    pub fade: Option<Dir>,
    /// The area an icon's outline encloses, in its own colour, under the outline.
    pub under: Option<(BezPath, [f32; 4])>,
    pub block: Option<Block>,
    /// A pale edge that wide around it, as a cut-out has.
    pub rim: f32,
    /// What the fill, or an icon's area, is printed with, and its dots laid out over it.
    pub print: Option<Print>,
    pub dots: Option<BezPath>,
}

/// How a shape's paint mixes with what the graphic drew under it, never with the footage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
}

fn blend_of(s: Option<&str>) -> Result<Blend, String> {
    Ok(match s {
        None | Some("normal") => Blend::Normal,
        Some("multiply") => Blend::Multiply,
        Some("screen") => Blend::Screen,
        Some(o) => return Err(format!("bad blend \"{o}\" (normal, multiply, screen)")),
    })
}

/// What an image node needs of the media its `assetId` names: the picture's upright size in pixels, or why it cannot
/// show it.
pub type Images = HashMap<String, Result<(u32, u32), String>>;

pub struct ImageContent {
    pub asset_id: String,
    /// The part of the upright picture the node shows, as shares of its width and height: left, top, right, bottom.
    pub src: [f32; 4],
    pub radius: f32,
    pub stroke: Option<([f32; 4], f32)>,
}

impl ShapeData {
    pub fn new(
        path: BezPath,
        fill: Option<[f32; 4]>,
        stroke: Option<([f32; 4], f32)>,
        dash: Option<[f32; 2]>,
        round_cap: bool,
    ) -> ShapeData {
        let mut polys: Vec<Poly> = Vec::new();
        let extend = |polys: &mut Vec<Poly>, x: f32, y: f32| {
            if let Some(pl) = polys.last_mut() {
                let (lx, ly) = pl.pts[pl.pts.len() - 1];
                let c = pl.cum[pl.cum.len() - 1] + ((x - lx).powi(2) + (y - ly).powi(2)).sqrt();
                pl.pts.push((x, y));
                pl.cum.push(c);
            }
        };
        kurbo::flatten(path.elements().iter().copied(), 0.1, |el| match el {
            PathEl::MoveTo(p) => {
                polys.push(Poly { pts: vec![(p.x as f32, p.y as f32)], cum: vec![0.0], closed: false })
            }
            PathEl::LineTo(p) => extend(&mut polys, p.x as f32, p.y as f32),
            PathEl::ClosePath => {
                let first = polys.last().map(|pl| pl.pts[0]);
                if let Some((fx, fy)) = first {
                    extend(&mut polys, fx, fy);
                    if let Some(pl) = polys.last_mut() {
                        pl.closed = true;
                    }
                }
            }
            _ => {}
        });
        let total = polys.iter().map(|p| p.cum[p.cum.len() - 1]).sum();
        ShapeData {
            path,
            fill,
            stroke,
            dash,
            round_cap,
            polys,
            total,
            blend: Blend::Normal,
            fade: None,
            under: None,
            block: None,
            rim: 0.0,
            print: None,
            dots: None,
        }
    }

    /// The shape printed with `print`.
    pub fn printed(mut self, print: Option<Print>) -> ShapeData {
        let on = self.under.as_ref().map_or(&self.path, |(area, _)| area);
        self.dots = print
            .filter(|p| p.kind == ink::Kind::Dots)
            .map(|p| ink::dots(kurbo::Shape::bounding_box(on), p.step))
            .filter(|d| !d.elements().is_empty());
        self.print = print;
        self
    }
}

pub struct NumFmt {
    pub decimals: u32,
    pub separator: String,
    pub prefix: String,
    pub suffix: String,
}

impl NumFmt {
    pub fn format(&self, v: f64) -> String {
        let neg = v < 0.0;
        let s = format!("{:.*}", self.decimals as usize, v.abs());
        let (int, frac) = match s.split_once('.') {
            Some((a, b)) => (a.to_string(), Some(b.to_string())),
            None => (s, None),
        };
        let mut grouped = String::new();
        for (i, ch) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                grouped.push_str(&self.separator);
            }
            grouped.push(ch);
        }
        let dec = if self.separator == "." { "," } else { "." };
        let frac = frac.map(|f| format!("{dec}{f}")).unwrap_or_default();
        format!("{}{}{grouped}{frac}{}", if neg { "−" } else { "" }, self.prefix, self.suffix)
    }
}

pub struct NumberContent {
    pub style: TextStyle,
    /// The smallest its role may be drawn, in u.
    pub min: f32,
    pub color: [f32; 4],
    pub weight: u16,
    pub fmt: NumFmt,
    pub base: f64,
    pub reserved: f32,
    pub align: f32,
    pub shadow: Option<Shadow>,
}

pub enum Content {
    Container {
        bg: Option<ShapeData>,
        clip: bool,
    },
    /// `min` is the smallest its role may be drawn, in u.
    Text {
        tl: TextLayout,
        shadow: Option<Shadow>,
        min: f32,
    },
    Number(Box<NumberContent>),
    Shape(ShapeData),
    Pending(Box<PendingPath>),
    Image(Box<ImageContent>),
}

pub struct PendingPath {
    d: String,
    on: String,
    pad: f32,
    fill: Option<[f32; 4]>,
    stroke: Option<([f32; 4], f32)>,
    dash: Option<[f32; 2]>,
    round_cap: bool,
    blend: Blend,
}

pub struct LNode {
    /// The node's place in the scene in the order it was laid out, which keys its cached text.
    pub index: usize,
    pub id: Option<String>,
    /// Where the node is in the scene, as `root.children[1]`.
    pub path: String,
    pub kind: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub content: Content,
    pub children: Vec<LNode>,
    pub motion: Motion,
    pub pivot: (f32, f32),
    /// The pivot from a scene time on, when the node flips out about another edge than its own pivot's.
    pub exit_pivot: Option<(f64, (f32, f32))>,
    /// A container's padding: top, right, bottom, left.
    pub pad: [f32; 4],
    /// With `grow`, how its size follows the children that have come in.
    pub grow: Option<Box<Grow>>,
    /// Whether it or a container inside it grows, so its children may move from their places.
    pub moving: bool,
    pub slot: Slot,
    /// The drop shadow under what it fills.
    pub shadow: Option<Drop>,
}

/// The thick side `spec` gives what is drawn in `own`.
fn block_of(spec: &Option<Value>, own: [f32; 4], theme: &Theme) -> Result<Option<Block>, String> {
    let Some(spec) = spec else { return Ok(None) };
    let spec = BlockSpec::deserialize(spec).map_err(|_| "block is a depth in u, or {depth, color}")?;
    let (depth, color) = match &spec {
        BlockSpec::Depth(depth) => (*depth, None),
        BlockSpec::Full(b) => (b.depth, b.color.as_deref()),
    };
    if !(0.0..=ink::MAX_BLOCK).contains(&depth) {
        return Err(format!("block is from 0 to {} u deep", ink::MAX_BLOCK));
    }
    let color = color.map(|c| parse_color(c, theme)).transpose()?.unwrap_or(ink::shaded(own, 0.45));
    Ok((depth > 0.0).then_some(Block { depth, color }))
}

fn print_of(spec: &Option<Value>, on: [f32; 4], theme: &Theme) -> Result<Option<Print>, String> {
    let Some(spec) = spec else { return Ok(None) };
    let spec = PrintSpec::deserialize(spec).map_err(|_| "print is \"dots\", \"grain\", or {kind, color, step}")?;
    let (kind, color, step) = match &spec {
        PrintSpec::Name(name) => (name.as_str(), None, None),
        PrintSpec::Full(p) => (p.kind.as_str(), p.color.as_deref(), p.step),
    };
    let kind = match kind {
        "dots" => ink::Kind::Dots,
        "grain" => ink::Kind::Grain,
        o => return Err(format!("bad print \"{o}\" (dots, grain)")),
    };
    let color = color.map(|c| parse_color(c, theme)).transpose()?.unwrap_or(ink::shaded(on, 0.2));
    Ok(Some(Print { kind, color, step: step.unwrap_or(14.0).clamp(4.0, 200.0) }))
}

/// The drop shadow `spec` gives a node that fills its outline with `fill`.
fn drop_of(spec: &Option<ShadowSpec>, fill: Option<[f32; 4]>, theme: &Theme) -> Result<Option<Drop>, String> {
    let filled = fill.is_some_and(|f| f[3] > 0.0);
    let d = match spec {
        None | Some(ShadowSpec::On(false)) => return Ok(None),
        Some(ShadowSpec::On(true)) => depth::DROP,
        Some(ShadowSpec::Drop(_)) if !filled => {
            return Err("shadow {…} works on a box, ellipse, plate or container with a fill".into());
        }
        Some(ShadowSpec::Drop(d)) => Drop {
            x: d.x.unwrap_or(depth::DROP.x),
            y: d.y.unwrap_or(depth::DROP.y),
            blur: d.blur.unwrap_or(depth::DROP.blur),
            color: d.color.as_deref().map(|c| parse_color(c, theme)).transpose()?.unwrap_or(depth::DROP.color),
        },
    };
    let offset = |v: f32| (-depth::MAX_SHADOW_OFFSET..=depth::MAX_SHADOW_OFFSET).contains(&v);
    if !(0.0..=depth::MAX_SHADOW_BLUR).contains(&d.blur) || !offset(d.x) || !offset(d.y) {
        return Err(format!(
            "a shadow's blur is from 0 to {} u, its x and y from -{1} to {1} u",
            depth::MAX_SHADOW_BLUR,
            depth::MAX_SHADOW_OFFSET
        ));
    }
    Ok(filled.then_some(d))
}

struct Ctx<'a> {
    fonts: &'a mut Fonts,
    theme: &'a Theme,
    images: &'a Images,
    clock: Clock<'a>,
    /// What `"padding": "safe"` keeps free: how far the title-safe area is from each edge of what the scene is placed in.
    safe: [f32; 4],
    on_plate: bool,
    ids: Vec<String>,
    numbers: HashMap<String, f64>,
    nodes: usize,
    chars: usize,
    path_bytes: usize,
    /// The largest size a text may take, by path, so the texts of one list share the size the smallest of them fits.
    caps: HashMap<String, f32>,
    /// Nodes laid out so far, those laid out again to share a row included.
    builds: usize,
}

/// What laying out a node counts, so a row can lay its items out again from where it started.
#[derive(Clone, Copy, Default)]
struct Mark {
    nodes: usize,
    ids: usize,
    chars: usize,
    path_bytes: usize,
}

impl Ctx<'_> {
    fn mark(&self) -> Mark {
        Mark { nodes: self.nodes, ids: self.ids.len(), chars: self.chars, path_bytes: self.path_bytes }
    }

    fn back_to(&mut self, m: Mark) {
        self.nodes = m.nodes;
        self.ids.truncate(m.ids);
        self.chars = m.chars;
        self.path_bytes = m.path_bytes;
    }
}

#[derive(Clone)]
struct Inherit {
    enter: Option<(PresetFull, f64)>,
    exit: Option<(PresetFull, Option<f64>)>,
}

fn pads(p: &Option<Pad>, auto: f32, safe: [f32; 4]) -> Result<[f32; 4], String> {
    Ok(match p {
        None => [0.0; 4],
        Some(Pad::All(v)) => [*v; 4],
        Some(Pad::List(l)) if l.len() == 2 => [l[0], l[1], l[0], l[1]],
        Some(Pad::List(l)) if l.len() == 4 => [l[0], l[1], l[2], l[3]],
        Some(Pad::Word(w)) if w == "auto" => [auto * 0.85, auto * 1.1, auto * 0.85, auto * 1.1],
        Some(Pad::Word(w)) if w == "safe" => safe,
        _ => {
            return Err(
                "padding is a number, [vertical, horizontal], [top, right, bottom, left], \"auto\" or \"safe\"".into(),
            );
        }
    })
}

/// A size in u, whether it fills its container, or an error.
fn dim(d: &Option<Dim>, numbers: &HashMap<String, f64>) -> Result<(Option<f32>, bool), String> {
    match d {
        None => Ok((None, false)),
        Some(Dim::U(v)) => Ok((Some(*v), false)),
        Some(Dim::Word(w)) if w == "fill" => Ok((None, true)),
        Some(Dim::Word(w)) => Err(format!("bad size \"{w}\" (a number in u, \"fill\", or {{value, of, max}})")),
        Some(Dim::Share(share)) => {
            let value =
                |id: &String| numbers.get(id).copied().ok_or_else(|| format!("size names no number id \"{id}\""));
            let own = value(&share.value)?;
            let largest = share.of.iter().map(value).collect::<Result<Vec<_>, _>>()?.into_iter().fold(own, f64::max);
            let ratio = if largest > 0.0 { (own / largest).clamp(0.0, 1.0) } else { 0.0 };
            Ok((Some(share.max * ratio as f32), false))
        }
    }
}

fn first_text_size(v: &Value) -> Option<f32> {
    let kind = v.get("type")?.as_str()?;
    if kind == "text" || kind == "number" {
        let r = v.get("role").and_then(|r| r.as_str()).unwrap_or(if kind == "number" { "display" } else { "body" });
        return v.get("size").and_then(|s| s.as_f64()).map(|s| s as f32).or(role(r).map(|r| r.size));
    }
    v.get("children")?.as_array()?.iter().find_map(first_text_size)
}

fn align_frac(s: Option<&str>, default: f32) -> Result<f32, String> {
    Ok(match s {
        None => default,
        Some("start" | "left" | "top") => 0.0,
        Some("center") => 0.5,
        Some("end" | "right" | "bottom" | "baseline") => 1.0,
        Some(o) => return Err(format!("bad align \"{o}\" (start, center, end)")),
    })
}

pub fn place_frac(s: &str) -> Result<(f32, f32), String> {
    Ok(match s {
        "topLeft" => (0.0, 0.0),
        "top" => (0.5, 0.0),
        "topRight" => (1.0, 0.0),
        "left" => (0.0, 0.5),
        "center" => (0.5, 0.5),
        "right" => (1.0, 0.5),
        "bottomLeft" => (0.0, 1.0),
        "bottom" => (0.5, 1.0),
        "bottomRight" => (1.0, 1.0),
        o => {
            return Err(format!(
                "bad place \"{o}\" (topLeft, top, topRight, left, center, right, bottomLeft, bottom, bottomRight)"
            ));
        }
    })
}

pub(super) fn rounded_rect(w: f32, h: f32, r: f32) -> BezPath {
    let (w, h) = (w as f64, h as f64);
    let r = (r as f64).min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.5523 * r;
    let mut p = BezPath::new();
    p.move_to((r, 0.0));
    p.line_to((w - r, 0.0));
    p.curve_to((w - r + k, 0.0), (w, r - k), (w, r));
    p.line_to((w, h - r));
    p.curve_to((w, h - r + k), (w - r + k, h), (w - r, h));
    p.line_to((r, h));
    p.curve_to((r - k, h), (0.0, h - r + k), (0.0, h - r));
    p.line_to((0.0, r));
    p.curve_to((0.0, r - k), (r - k, 0.0), (r, 0.0));
    p.close_path();
    p
}

fn ellipse(w: f32, h: f32) -> BezPath {
    let (rx, ry) = (w as f64 / 2.0, h as f64 / 2.0);
    let (kx, ky) = (0.5523 * rx, 0.5523 * ry);
    let mut p = BezPath::new();
    p.move_to((rx, 0.0));
    p.curve_to((rx + kx, 0.0), (2.0 * rx, ry - ky), (2.0 * rx, ry));
    p.curve_to((2.0 * rx, ry + ky), (rx + kx, 2.0 * ry), (rx, 2.0 * ry));
    p.curve_to((rx - kx, 2.0 * ry), (0.0, ry + ky), (0.0, ry));
    p.curve_to((0.0, ry - ky), (rx - kx, 0.0), (rx, 0.0));
    p.close_path();
    p
}

fn parse_d(d: &str) -> Result<BezPath, String> {
    BezPath::from_svg(d).map_err(|e| format!("bad path data: {e}"))
}

fn target_of(kind: &str) -> Target {
    match kind {
        "text" => Target::Text,
        "number" => Target::Number,
        "path" | "ellipse" => Target::Path,
        "stack" | "row" | "group" | "plate" => Target::Container,
        _ => Target::Leaf,
    }
}

fn is_container(kind: &str) -> bool {
    matches!(kind, "stack" | "row" | "group" | "plate")
}

const KINDS: &[&str] =
    &["text", "number", "box", "ellipse", "path", "stack", "row", "group", "plate", "image", "icon", "person"];

fn stroke_of(
    color: &Option<String>,
    width: Option<f32>,
    default: f32,
    theme: &Theme,
) -> Result<Option<([f32; 4], f32)>, String> {
    let Some(c) = color else { return Ok(None) };
    let w = width.unwrap_or(default);
    if !(0.0..=MAX_STROKE).contains(&w) {
        return Err(format!("strokeWidth must be from 0 to {MAX_STROKE} u"));
    }
    Ok(Some((parse_color(c, theme)?, w)))
}

fn check_dash(dash: Option<[f32; 2]>) -> Result<Option<[f32; 2]>, String> {
    match dash {
        Some([on, off]) if !(on >= 0.0 && off > 0.0 && on <= MAX_SIDE && off <= MAX_SIDE) => {
            Err("dash is [on, off] in u, off above 0".into())
        }
        dash => Ok(dash),
    }
}

/// Widths for items that need `need` and take at least `floor`, within `room`: an item gets what it needs or an
/// equal share of what the others leave, whichever is less, and never less than its floor.
fn share(need: &[f32], floor: &[f32], room: f32) -> Vec<f32> {
    let mut out: Vec<Option<f32>> = vec![None; need.len()];
    let mut left = room;
    loop {
        let open: Vec<usize> = (0..need.len()).filter(|&k| out[k].is_none()).collect();
        if open.is_empty() {
            break;
        }
        let each = left / open.len() as f32;
        let wide: Vec<usize> = open.iter().copied().filter(|&k| floor[k] > each).collect();
        let narrow: Vec<usize> = open.iter().copied().filter(|&k| need[k] <= each).collect();
        let (settle, by) = match (wide.is_empty(), narrow.is_empty()) {
            (false, _) => (wide, floor),
            (true, false) => (narrow, need),
            (true, true) => {
                for k in open {
                    out[k] = Some(each);
                }
                break;
            }
        };
        for k in settle {
            out[k] = Some(by[k]);
            left -= by[k];
        }
    }
    out.into_iter().map(|w| w.unwrap_or(0.0).max(1.0)).collect()
}

/// Lays out the items of a row that did not fit it again, each in its share of `room` instead of what the items
/// before it left, so one long item does not leave the next ones nothing.
fn share_row(
    ctx: &mut Ctx,
    items: &[(&Value, String, Inherit)],
    room: f32,
    depth: usize,
    start: Mark,
) -> Result<Vec<LNode>, String> {
    let lay = |ctx: &mut Ctx, avail: &[f32]| -> Result<Vec<LNode>, String> {
        ctx.back_to(start);
        items
            .iter()
            .zip(avail)
            .map(|((v, path, inherit), &a)| build(ctx, v, path.clone(), depth, a, None, None, inherit.clone()))
            .collect()
    };
    let need: Vec<f32> = lay(ctx, &vec![room; items.len()])?.iter().map(|n| n.w).collect();
    let mut floor = vec![0.0; items.len()];
    let mut nodes = Vec::new();
    for _ in 0..2 {
        let widths = share(&need, &floor, room);
        let avail: Vec<f32> = widths.iter().zip(&need).map(|(w, n)| if w >= n { room } else { *w }).collect();
        nodes = lay(ctx, &avail)?;
        let wider: Vec<usize> = (0..nodes.len()).filter(|&k| nodes[k].w > widths[k] + 0.5).collect();
        if wider.is_empty() || nodes.iter().map(|n| n.w).sum::<f32>() <= room + 0.5 {
            break;
        }
        for k in wider {
            floor[k] = nodes[k].w;
        }
    }
    Ok(nodes)
}

#[allow(clippy::too_many_arguments)]
fn build(
    ctx: &mut Ctx,
    v: &Value,
    path: String,
    depth: usize,
    avail: f32,
    forced_w: Option<f32>,
    forced_h: Option<f32>,
    inherit: Inherit,
) -> Result<LNode, String> {
    let spec = parse_node(v, &path)?;
    if spec.kind == "person" {
        let (w, _) = dim(&spec.w, &ctx.numbers).map_err(|e| format!("{path}: {e}"))?;
        let w = w.or(forced_w).unwrap_or(240.0);
        let mut whole = v.clone();
        for key in ["name", "color", "fill", "block", "print", "rim"] {
            whole.as_object_mut().map(|fields| fields.remove(key));
        }
        whole["type"] = Value::from("group");
        whole["w"] = Value::from(w);
        whole["h"] = Value::from(w);
        whole["children"] = super::person::nodes(&spec, w, ctx.nodes);
        return build(ctx, &whole, path, depth, avail, Some(w), forced_h, inherit);
    }
    let err =
        |e: String| format!("{}{}: {e}", path, spec.id.as_ref().map(|i| format!(" (id \"{i}\")")).unwrap_or_default());
    ctx.nodes += 1;
    if ctx.nodes > MAX_NODES {
        return Err(err(format!("a scene has at most {MAX_NODES} nodes")));
    }
    if depth > MAX_DEPTH {
        return Err(err(format!("nodes nest at most {MAX_DEPTH} deep")));
    }
    ctx.builds += 1;
    if !KINDS.contains(&spec.kind.as_str()) {
        return Err(err(format!("unknown type \"{}\" (types: {})", spec.kind, KINDS.join(", "))));
    }
    if spec.grow.is_some() && !is_container(&spec.kind) {
        return Err(err("grow works on a stack, row, plate or group".into()));
    }
    if spec.blend.is_some() && !matches!(spec.kind.as_str(), "box" | "ellipse" | "path") {
        return Err(err("blend works on a box, ellipse or path".into()));
    }
    if (spec.asset_id.is_some() || spec.crop.is_some()) && spec.kind != "image" {
        return Err(err("assetId and crop belong to an image".into()));
    }
    if let Some(id) = &spec.id {
        if ctx.ids.contains(id) {
            return Err(err(format!("id \"{id}\" is used twice")));
        }
        ctx.ids.push(id.clone());
    }
    let index = ctx.nodes;
    let kind = spec.kind.clone();
    let kind_name = KINDS.iter().copied().find(|k| *k == kind).unwrap_or("group");
    let mut motion = Motion::default();
    let mut pivot_preset: Option<[f32; 2]> = None;
    let mut flip_out: Option<(f64, [f32; 2])> = None;

    let own_enter = spec.enter.as_ref().map(PresetSpec::full);
    let own_exit = spec.exit.as_ref().map(PresetSpec::full);
    let mut child_enter: Option<(PresetFull, f64, f64)> = None;
    let mut child_exit: Option<(PresetFull, Option<f64>, f64)> = None;
    let enter = match own_enter {
        Some(p) => {
            let at = p.at.as_ref().map(|a| ctx.clock.resolve(a)).transpose().map_err(err)?.unwrap_or(0.0);
            Some((p, at))
        }
        None => inherit.enter.clone(),
    };
    let plain_fade = PresetFull { preset: "fade".into(), dur: Some(0.3), ..Default::default() };
    let whole = |p: &PresetFull| p.stagger.is_none() || !is_container(&kind);
    let mut presence: Vec<Track> = Vec::new();
    if let Some((p, at)) = enter.as_ref().filter(|(p, _)| whole(p)) {
        presence.extend(entered(p, *at, &target_of(&kind)));
    }
    if let Some((p, at)) = enter {
        match p.stagger {
            Some(stagger) if is_container(&kind) => {
                child_enter = Some((PresetFull { stagger: None, ..p.clone() }, at, stagger));
                if spec.fill.is_some() || kind == "plate" {
                    apply_enter(&mut motion, &plain_fade, at, Target::Container).map_err(err)?;
                }
            }
            _ => pivot_preset = apply_enter(&mut motion, &p, at, target_of(&kind)).map_err(err)?,
        }
    }
    let exit = match own_exit {
        Some(p) => {
            let at = p.at.as_ref().map(|a| ctx.clock.resolve(a)).transpose().map_err(err)?;
            Some((p, at))
        }
        None => inherit.exit.clone(),
    };
    if let Some((p, at)) = exit.as_ref().filter(|(p, _)| whole(p)) {
        presence.extend(left(p, *at, ctx.clock.duration));
    }
    if let Some((p, at)) = exit {
        match p.stagger {
            Some(stagger) if is_container(&kind) => {
                child_exit = Some((PresetFull { stagger: None, ..p.clone() }, at, stagger));
                if spec.fill.is_some() || kind == "plate" {
                    let n = spec.children.len().max(1) as f64;
                    let last = at.map(|a| a + (n - 1.0) * stagger);
                    apply_exit(&mut motion, &plain_fade, last, ctx.clock.duration, Target::Container).map_err(err)?;
                }
            }
            _ => {
                let pv = apply_exit(&mut motion, &p, at, ctx.clock.duration, target_of(&kind)).map_err(err)?;
                // A flip out turns about its own edge, also after an entrance from another one.
                if let Some(pv) = pv.filter(|_| p.preset == "flip") {
                    flip_out = Some((at.unwrap_or(ctx.clock.duration - super::anim::exit_dur(&p)), pv));
                }
                pivot_preset = pivot_preset.or(pv);
            }
        }
    }
    let tracks = [
        (&spec.x, "x"),
        (&spec.y, "y"),
        (&spec.rotation, "rotation"),
        (&spec.scale, "scale"),
        (&spec.scale_x, "scaleX"),
        (&spec.scale_y, "scaleY"),
        (&spec.opacity, "opacity"),
        (&spec.tilt_x, "tiltX"),
        (&spec.tilt_y, "tiltY"),
        (&spec.blur, "blur"),
        (&spec.trim, "trim"),
        (&spec.trim_start, "trimStart"),
        (&spec.value, "value"),
    ];
    for (a, what) in tracks {
        if a.as_ref().is_some_and(|a| a.keys() > MAX_KEYS) {
            return Err(err(format!("{what} has more than {MAX_KEYS} keyframes")));
        }
    }
    let track = |a: &Option<AnimSpec>, what: &str| -> Result<Option<Track>, String> {
        a.as_ref().map(|a| ctx.clock.track(a).map_err(|e| err(format!("{what}: {e}")))).transpose()
    };
    let add = |dest: &mut Vec<Track>, t: Option<Track>| dest.extend(t);
    add(&mut motion.x, track(&spec.x, "x")?);
    add(&mut motion.y, track(&spec.y, "y")?);
    add(&mut motion.rotation, track(&spec.rotation, "rotation")?);
    add(&mut motion.scale, track(&spec.scale, "scale")?);
    add(&mut motion.sx, track(&spec.scale_x, "scaleX")?);
    add(&mut motion.sy, track(&spec.scale_y, "scaleY")?);
    add(&mut motion.opacity, track(&spec.opacity, "opacity")?);
    add(&mut motion.tilt_x, track(&spec.tilt_x, "tiltX")?);
    add(&mut motion.tilt_y, track(&spec.tilt_y, "tiltY")?);
    add(&mut motion.blur, track(&spec.blur, "blur")?);
    let finite = |ts: &[Track], most: f64| ts.iter().flat_map(Track::values).all(|v| v.is_finite() && v.abs() <= most);
    if !finite(&motion.tilt_x, 3600.0) || !finite(&motion.tilt_y, 3600.0) || !finite(&motion.blur, depth::MAX_BLUR) {
        return Err(err(format!(
            "tiltX and tiltY are from -3600 to 3600 degrees, blur from 0 to {} u",
            depth::MAX_BLUR
        )));
    }
    add(&mut motion.trim, track(&spec.trim, "trim")?);
    motion.trim_start = track(&spec.trim_start, "trimStart")?;

    let (w_spec, w_fill) = dim(&spec.w, &ctx.numbers).map_err(err)?;
    let (h_spec, _) = dim(&spec.h, &ctx.numbers).map_err(err)?;
    if [w_spec, h_spec].into_iter().flatten().any(|s| !(0.0..=MAX_SIDE).contains(&s)) {
        return Err(err(format!("w and h are from 0 to {MAX_SIDE} u")));
    }
    let theme = ctx.theme;
    let color_of = |s: &Option<String>, d: &str| parse_color(s.as_deref().unwrap_or(d), theme);
    let dash = check_dash(spec.dash).map_err(err)?;
    let blend = blend_of(spec.blend.as_deref()).map_err(err)?;
    let fade = spec.fade.as_deref().map(|side| dir(Some(side), Dir::Left)).transpose().map_err(err)?;
    if fade.is_some() && kind != "box" && !is_container(&kind) {
        return Err(err("fade works on a box, or a container with a fill".into()));
    }

    let mut children = Vec::new();
    let mut pad = [0.0; 4];
    let mut grow = None;
    let mut shadow = None;
    let (w, h, content);
    match kind.as_str() {
        "text" | "number" => {
            let default_role = if kind == "number" { "display" } else { "body" };
            let rname = spec.role.clone().unwrap_or_else(|| default_role.into());
            let r =
                role(&rname).ok_or_else(|| err(format!("unknown role \"{rname}\" (roles: {})", ROLES.join(", "))))?;
            let size = spec.size.unwrap_or(r.size);
            if !(4.0..=MAX_SIDE).contains(&size) {
                return Err(err(format!("size is from 4 to {MAX_SIDE} u")));
            }
            let min = r.min.min(size);
            let base_color = color_of(&spec.color, "text").map_err(err)?;
            let weight = spec.weight.unwrap_or(r.weight).clamp(100, 900);
            let upper = match spec.case.as_deref() {
                Some("upper") => true,
                Some("none") => false,
                None => r.upper,
                Some(o) => return Err(err(format!("bad case \"{o}\" (upper, none)"))),
            };
            let family = spec.font.clone().unwrap_or_else(|| theme.font.clone());
            if !ctx.fonts.families.contains(&family) {
                return Err(err(format!(
                    "font \"{family}\" is not bundled (fonts: {})",
                    ctx.fonts.families.join(", ")
                )));
            }
            let align = align_frac(spec.text_align.as_deref(), 0.0).map_err(err)?;
            let fit_from = ctx.caps.get(&path).map_or(size, |cap| cap.min(size));
            let style = TextStyle {
                family,
                size: fit_from,
                min_size: min.min(fit_from),
                max_lines: spec.max_lines.unwrap_or(r.lines).clamp(1, 12),
                tracking: spec.tracking.unwrap_or(r.tracking).clamp(-0.5, 2.0),
                line_height: spec.line_height.unwrap_or(r.line_height).clamp(0.5, 4.0),
                align,
                tnum: kind == "number",
                balance: true,
                ellipsis: kind == "text",
            };
            let shadow_on = match &spec.shadow {
                None => theme.shadow && !ctx.on_plate,
                Some(ShadowSpec::On(on)) => *on,
                Some(ShadowSpec::Drop(_)) => return Err(err(format!("a {kind}'s shadow is true or false"))),
            };
            let block = block_of(&spec.block, base_color, theme).map_err(err)?;
            let soft = Shadow { dy: size * 0.04, blur: size * 0.16, color: [0.0, 0.0, 0.0, 0.5], block };
            let shadow =
                shadow_on.then_some(soft).or(block.map(|_| Shadow { dy: 0.0, blur: 0.0, color: [0.0; 4], ..soft }));
            if kind == "text" {
                let mut runs = Vec::new();
                if let Some(spans) = &spec.spans {
                    for s in spans {
                        match s {
                            SpanSpec::Plain(t) => runs.push(Run { text: t.clone(), color: base_color, weight }),
                            SpanSpec::Styled(st) => runs.push(Run {
                                text: st.text.clone(),
                                color: match &st.color {
                                    Some(c) => parse_color(c, theme).map_err(err)?,
                                    None => base_color,
                                },
                                weight: st.weight.unwrap_or(weight).clamp(100, 900),
                            }),
                        }
                    }
                } else {
                    let text = spec.text.clone().ok_or_else(|| err("text needs \"text\" or \"spans\"".into()))?;
                    runs.push(Run { text, color: base_color, weight });
                }
                ctx.chars += runs.iter().map(|r| r.text.chars().count()).sum::<usize>();
                if ctx.chars > MAX_TEXT_CHARS {
                    return Err(err(format!("a scene has at most {MAX_TEXT_CHARS} characters of text")));
                }
                if upper {
                    for r in &mut runs {
                        r.text = r.text.to_uppercase();
                    }
                }
                let tl = lay_out(ctx.fonts, &runs, &style, avail, forced_w);
                w = tl.w;
                h = tl.h;
                content = Content::Text { tl, shadow, min: r.min };
            } else {
                let fmt = NumFmt {
                    decimals: spec.decimals.unwrap_or(0).min(6),
                    separator: spec.separator.clone().unwrap_or_else(|| theme.separator.clone()),
                    prefix: spec.prefix.clone().unwrap_or_default(),
                    suffix: spec.suffix.clone().unwrap_or_default(),
                };
                let (base, mut values) = match &spec.value {
                    None => return Err(err("number needs \"value\"".into())),
                    Some(AnimSpec::Const(v)) => (*v, vec![*v]),
                    Some(a) => {
                        let t = ctx.clock.track(a).map_err(err)?;
                        motion.value = Some(t.clone());
                        (t.last(), t.values())
                    }
                };
                if !values.iter().all(|v| v.is_finite() && v.abs() < 1e15) {
                    return Err(err("a number's values are finite and below 10^15".into()));
                }
                if let Some(c) = &motion.count {
                    values.push(c.from);
                }
                let widest =
                    values.iter().map(|v| fmt.format(*v)).max_by_key(|s| s.chars().count()).unwrap_or_default();
                let run = |t: String| vec![Run { text: t, color: base_color, weight }];
                let single = TextStyle { max_lines: 1, ..style.clone() };
                let tl =
                    lay_out(ctx.fonts, &run(widest.replace(|c: char| c.is_ascii_digit(), "0")), &single, avail, None);
                let fixed = TextStyle { size: tl.size, min_size: tl.size, ..single };
                w = forced_w.unwrap_or(tl.w).max(tl.w);
                h = tl.h;
                content = Content::Number(Box::new(NumberContent {
                    style: fixed,
                    min: r.min,
                    color: base_color,
                    weight,
                    fmt,
                    base,
                    reserved: w,
                    align,
                    shadow,
                }));
            }
        }
        "box" | "ellipse" => {
            w = forced_w.or(w_spec).unwrap_or(if w_fill { avail } else { 0.0 });
            h = forced_h.or(h_spec).unwrap_or(0.0);
            if w <= 0.0 || h <= 0.0 {
                return Err(err(format!(
                    "{kind} needs w and h (numbers in u, or \"fill\" inside a stack, row or group)"
                )));
            }
            let fill = spec.fill.as_ref().map(|c| parse_color(c, theme)).transpose().map_err(err)?;
            let stroke = stroke_of(&spec.stroke, spec.stroke_width, 4.0, theme).map_err(err)?;
            let fill = if fill.is_none() && stroke.is_none() {
                Some(parse_color("accent", theme).map_err(err)?)
            } else {
                fill
            };
            shadow = drop_of(&spec.shadow, fill, theme).map_err(err)?;
            let p = if kind == "box" { rounded_rect(w, h, spec.radius.unwrap_or(0.0)) } else { ellipse(w, h) };
            let shape = ShapeData::new(p, fill, stroke, dash, spec.cap.as_deref() != Some("butt"));
            let block = block_of(&spec.block, fill.unwrap_or([0.0; 4]), theme).map_err(err)?;
            let print = print_of(&spec.print, fill.unwrap_or([0.0; 4]), theme).map_err(err)?;
            content = Content::Shape(ShapeData { blend, fade, block, ..shape }.printed(print));
        }
        "icon" => {
            let name =
                spec.name.as_deref().ok_or_else(|| err("icon needs \"name\", what it shows in English".into()))?;
            let icon = super::icons::find(name).map_err(err)?;
            let side = forced_w.or(w_spec).or(w_fill.then_some(avail)).or(forced_h.or(h_spec)).unwrap_or(240.0);
            (w, h) = (side, side);
            let scaled = |d: &str| -> Result<BezPath, String> {
                let mut p = parse_d(d).map_err(err)?;
                p.apply_affine(Affine::scale((side / super::icons::SIDE) as f64));
                Ok(p)
            };
            let line = color_of(&spec.color, "ink").map_err(err)?;
            let area = color_of(&spec.fill, "accent").map_err(err)?;
            let under = if icon.area.is_empty() { None } else { Some((scaled(icon.area)?, area)) };
            let shape = ShapeData::new(scaled(icon.outline)?, Some(line), None, None, true);
            let block = block_of(&spec.block, area, theme).map_err(err)?;
            let print = print_of(&spec.print, area, theme).map_err(err)?.filter(|_| under.is_some());
            let rim = spec.rim.unwrap_or(0.0).clamp(0.0, 60.0);
            content = Content::Shape(ShapeData { under, block, rim, ..shape }.printed(print));
        }
        "image" => {
            let id = spec
                .asset_id
                .clone()
                .ok_or_else(|| err("image needs \"assetId\", the id of a picture of the project".into()))?;
            let (pw, ph) = ctx
                .images
                .get(&id)
                .cloned()
                .unwrap_or_else(|| Err(format!("assetId \"{id}\" names no media of the project")))
                .map_err(err)?;
            let crop = spec.crop.unwrap_or([0.0; 4]);
            if !crop.iter().all(|c| (0.0..1.0).contains(c)) || crop[0] + crop[2] > 0.95 || crop[1] + crop[3] > 0.95 {
                return Err(err(
                    "crop is [left, top, right, bottom], shares from 0 to 1 that leave at least 5% of the picture"
                        .into(),
                ));
            }
            let mut src = [crop[0], crop[1], 1.0 - crop[2], 1.0 - crop[3]];
            let ratio = (src[2] - src[0]) * pw as f32 / ((src[3] - src[1]) * ph as f32);
            let set_w = forced_w.or(w_spec).or(w_fill.then_some(avail));
            (w, h) = match (set_w, forced_h.or(h_spec)) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w / ratio),
                (None, Some(h)) => (h * ratio, h),
                (None, None) => {
                    return Err(err(
                        "image needs w or h (u, or \"fill\" inside a stack, row or group); the other follows its picture"
                            .into(),
                    ));
                }
            };
            if !(w > 0.0 && h > 0.0 && w <= MAX_SIDE && h <= MAX_SIDE) {
                return Err(err(format!("an image is from 0 to {MAX_SIDE} u on each side")));
            }
            let (along_x, shown) = if w / h > ratio { (false, ratio / (w / h)) } else { (true, (w / h) / ratio) };
            let (a, b) = if along_x { (0, 2) } else { (1, 3) };
            let (mid, half) = ((src[a] + src[b]) / 2.0, (src[b] - src[a]) * shown / 2.0);
            (src[a], src[b]) = (mid - half, mid + half);
            let stroke = stroke_of(&spec.stroke, spec.stroke_width, 2.0, theme).map_err(err)?;
            shadow = drop_of(&spec.shadow, Some([0.0, 0.0, 0.0, 1.0]), theme).map_err(err)?;
            let radius = spec.radius.unwrap_or(0.0).clamp(0.0, MAX_SIDE);
            content = Content::Image(Box::new(ImageContent { asset_id: id, src, radius, stroke }));
        }
        "path" => {
            let d = spec.d.clone().ok_or_else(|| err("path needs \"d\"".into()))?;
            ctx.path_bytes += d.len();
            if ctx.path_bytes > MAX_PATH_BYTES {
                return Err(err(format!("a scene has at most {MAX_PATH_BYTES} bytes of path data")));
            }
            let fill = spec.fill.as_ref().map(|c| parse_color(c, theme)).transpose().map_err(err)?;
            let stroke = match (&spec.stroke, fill) {
                (Some(_), _) => stroke_of(&spec.stroke, spec.stroke_width, 6.0, theme).map_err(err)?,
                (None, None) => stroke_of(&Some("accent".into()), spec.stroke_width, 6.0, theme).map_err(err)?,
                (None, Some(_)) => None,
            };
            let round_cap = spec.cap.as_deref() != Some("butt");
            shadow = drop_of(&spec.shadow, None, theme).map_err(err)?;
            let mut p = parse_d(&d).map_err(err)?;
            if let Some(on) = &spec.on {
                w = 0.0;
                h = 0.0;
                let pad = spec.pad.unwrap_or(0.0).clamp(-MAX_SIDE, MAX_SIDE);
                content = Content::Pending(Box::new(PendingPath {
                    d,
                    on: on.clone(),
                    pad,
                    fill,
                    stroke,
                    dash,
                    round_cap,
                    blend,
                }));
            } else {
                match (forced_w.or(w_spec), forced_h.or(h_spec)) {
                    (Some(bw), Some(bh)) => {
                        p.apply_affine(Affine::new([bw as f64 / 100.0, 0.0, 0.0, bh as f64 / 100.0, 0.0, 0.0]));
                        w = bw;
                        h = bh;
                    }
                    _ => {
                        let b = kurbo::Shape::bounding_box(&p);
                        w = (b.x1.max(0.0) as f32).min(MAX_SIDE);
                        h = (b.y1.max(0.0) as f32).min(MAX_SIDE);
                    }
                }
                let own = fill.unwrap_or([0.0; 4]);
                let block = block_of(&spec.block, own, theme).map_err(err)?;
                let print = print_of(&spec.print, own, theme).map_err(err)?.filter(|_| fill.is_some());
                let rim = spec.rim.unwrap_or(0.0).clamp(0.0, 60.0);
                let shape = ShapeData { blend, block, rim, ..ShapeData::new(p, fill, stroke, dash, round_cap) };
                content = Content::Shape(shape.printed(print));
            }
        }
        _ => {
            let auto = first_text_size(v).map_or(24.0, |s| s * 0.73);
            let pad_spec = spec.padding.clone().or(if kind == "plate" { Some(Pad::Word("auto".into())) } else { None });
            pad = pads(&pad_spec, auto, ctx.safe).map_err(err)?;
            if pad.iter().any(|p| !(0.0..=MAX_SIDE).contains(p)) {
                return Err(err(format!("padding is from 0 to {MAX_SIDE} u")));
            }
            let gap = spec
                .gap
                .unwrap_or(if kind == "plate" { (auto * 0.45).round() } else { 0.0 })
                .clamp(-MAX_SIDE, MAX_SIDE);
            let outer_w = forced_w.or(w_spec);
            let outer_h = forced_h.or(h_spec);
            let inner_avail = (outer_w.unwrap_or(avail) - pad[1] - pad[3]).max(1.0);
            let was_on_plate = ctx.on_plate;
            let bg_fill = match (&spec.fill, kind.as_str()) {
                (Some(c), _) => Some(parse_color(c, theme).map_err(err)?),
                (None, "plate") => Some(parse_color("plate", theme).map_err(err)?),
                _ => None,
            };
            if bg_fill.is_some_and(|c| c[3] > 0.5) {
                ctx.on_plate = true;
            }
            let child_specs: Vec<&Value> = spec.children.iter().collect();
            let mut flags = Vec::new();
            for (i, c) in child_specs.iter().enumerate() {
                let cs = parse_node(c, &format!("{path}.children[{i}]"))?;
                let wf = matches!(&cs.w, Some(Dim::Word(x)) if x == "fill");
                let hf = matches!(&cs.h, Some(Dim::Word(x)) if x == "fill");
                flags.push((wf, hf, cs.on.is_some() && cs.kind == "path", cs.place.clone()));
            }
            let flow: Vec<usize> = (0..child_specs.len()).filter(|&i| !flags[i].2).collect();
            let n_flow = flow.len();
            let scene_dur = ctx.clock.duration;
            let inherit_for = |i: usize| -> Inherit {
                let k = flow.iter().position(|&f| f == i).unwrap_or(0);
                Inherit {
                    enter: child_enter.as_ref().map(|(p, at, s)| (p.clone(), at + k as f64 * s)),
                    exit: child_exit.as_ref().map(|(p, at, s)| {
                        let dur = p.dur.unwrap_or(0.3);
                        match at {
                            Some(a) => (p.clone(), Some(a + k as f64 * s)),
                            None => (p.clone(), Some(scene_dur - dur - (n_flow - 1 - k) as f64 * s)),
                        }
                    }),
                }
            };
            let mut built: Vec<Option<LNode>> = (0..child_specs.len()).map(|_| None).collect();
            let cpath = |i: usize| format!("{path}.children[{i}]");
            let cross = align_frac(spec.align.as_deref(), 0.0).map_err(err)?;
            let gaps = gap * n_flow.saturating_sub(1) as f32;
            match kind.as_str() {
                "stack" | "plate" => {
                    for &i in flow.iter().filter(|&&i| !flags[i].0) {
                        built[i] = Some(build(
                            ctx,
                            child_specs[i],
                            cpath(i),
                            depth + 1,
                            inner_avail,
                            None,
                            None,
                            inherit_for(i),
                        )?);
                    }
                    let content_w = built.iter().flatten().map(|n| n.w).fold(0.0f32, f32::max);
                    let inner_w = match outer_w {
                        Some(ow) => ow - pad[1] - pad[3],
                        None if content_w > 0.0 => content_w,
                        None => inner_avail,
                    };
                    for &i in flow.iter().filter(|&&i| flags[i].0) {
                        built[i] = Some(build(
                            ctx,
                            child_specs[i],
                            cpath(i),
                            depth + 1,
                            inner_w,
                            Some(inner_w),
                            None,
                            inherit_for(i),
                        )?);
                    }
                    let total: f32 = flow.iter().filter_map(|&i| built[i].as_ref()).map(|n| n.h).sum::<f32>() + gaps;
                    let inner_h = outer_h.map_or(total, |oh| oh - pad[0] - pad[2]);
                    let (mut cursor, extra) = match spec.justify.as_deref() {
                        Some("center") => ((inner_h - total) / 2.0, 0.0),
                        Some("end") => (inner_h - total, 0.0),
                        Some("between") if n_flow > 1 => (0.0, (inner_h - total) / (n_flow - 1) as f32),
                        _ => (0.0, 0.0),
                    };
                    for &i in &flow {
                        if let Some(n) = built[i].as_mut() {
                            n.x = pad[3] + cross * (inner_w - n.w);
                            n.y = pad[0] + cursor;
                            cursor += n.h + gap + extra;
                        }
                    }
                    w = inner_w + pad[1] + pad[3];
                    h = inner_h + pad[0] + pad[2];
                }
                "row" => {
                    let reserved: f32 = flow
                        .iter()
                        .filter(|&&i| !flags[i].0 && flags[i].1)
                        .map(|&i| child_specs[i].get("w").and_then(|w| w.as_f64()).unwrap_or(0.0) as f32)
                        .sum();
                    let items: Vec<usize> = flow.iter().copied().filter(|&i| !flags[i].0 && !flags[i].1).collect();
                    let room = (inner_avail - reserved - gaps).max(1.0);
                    let start = ctx.mark();
                    let mut used = 0.0;
                    for &i in &items {
                        let a = (room - used).max(1.0);
                        let n = build(ctx, child_specs[i], cpath(i), depth + 1, a, None, None, inherit_for(i))?;
                        used += n.w;
                        built[i] = Some(n);
                    }
                    if items.len() > 1 && used > room + 0.5 && ctx.builds < MAX_BUILDS {
                        let row: Vec<(&Value, String, Inherit)> =
                            items.iter().map(|&i| (child_specs[i], cpath(i), inherit_for(i))).collect();
                        let shared = share_row(ctx, &row, room, depth + 1, start)?;
                        used = shared.iter().map(|n| n.w).sum();
                        for (&i, n) in items.iter().zip(shared) {
                            built[i] = Some(n);
                        }
                    }
                    let content_h0 = built.iter().flatten().map(|n| n.h).fold(0.0f32, f32::max);
                    let inner_h_fixed = outer_h.map(|oh| oh - pad[0] - pad[2]);
                    for &i in flow.iter().filter(|&&i| !flags[i].0 && flags[i].1) {
                        let fh = Some(inner_h_fixed.unwrap_or(content_h0));
                        let n = build(
                            ctx,
                            child_specs[i],
                            cpath(i),
                            depth + 1,
                            inner_avail - used,
                            None,
                            fh,
                            inherit_for(i),
                        )?;
                        used += n.w;
                        built[i] = Some(n);
                    }
                    let n_fill = flow.iter().filter(|&&i| flags[i].0).count();
                    let inner_w_total = outer_w.map(|ow| ow - pad[1] - pad[3]);
                    if n_fill > 0 {
                        let rem = (inner_w_total.unwrap_or(inner_avail) - used - gaps).max(1.0) / n_fill as f32;
                        for &i in flow.iter().filter(|&&i| flags[i].0) {
                            let fh = flags[i].1.then_some(inner_h_fixed.unwrap_or(content_h0));
                            built[i] = Some(build(
                                ctx,
                                child_specs[i],
                                cpath(i),
                                depth + 1,
                                rem,
                                Some(rem),
                                fh,
                                inherit_for(i),
                            )?);
                        }
                    }
                    let total: f32 = flow.iter().filter_map(|&i| built[i].as_ref()).map(|n| n.w).sum::<f32>() + gaps;
                    let inner_w = inner_w_total.unwrap_or(total);
                    let content_h = flow.iter().filter_map(|&i| built[i].as_ref()).map(|n| n.h).fold(0.0f32, f32::max);
                    let inner_h = inner_h_fixed.unwrap_or(content_h);
                    let (mut cursor, extra) = match spec.justify.as_deref() {
                        Some("center") => ((inner_w - total) / 2.0, 0.0),
                        Some("end") => (inner_w - total, 0.0),
                        Some("between") if n_flow > 1 => (0.0, (inner_w - total) / (n_flow - 1) as f32),
                        _ => (0.0, 0.0),
                    };
                    for &i in &flow {
                        if let Some(n) = built[i].as_mut() {
                            n.x = pad[3] + cursor;
                            n.y = pad[0] + cross * (inner_h - n.h);
                            cursor += n.w + gap + extra;
                        }
                    }
                    w = inner_w + pad[1] + pad[3];
                    h = inner_h + pad[0] + pad[2];
                }
                _ => {
                    for &i in flow.iter().filter(|&&i| !flags[i].0 && !flags[i].1) {
                        built[i] = Some(build(
                            ctx,
                            child_specs[i],
                            cpath(i),
                            depth + 1,
                            inner_avail,
                            None,
                            None,
                            inherit_for(i),
                        )?);
                    }
                    let fit = |side: fn(&LNode) -> f32| built.iter().flatten().map(side).fold(0.0f32, f32::max);
                    let mut inner_w = outer_w.map(|ow| ow - pad[1] - pad[3]).unwrap_or_else(|| fit(|n| n.w));
                    let mut inner_h = outer_h.map(|oh| oh - pad[0] - pad[2]).unwrap_or_else(|| fit(|n| n.h));
                    for &i in flow.iter().filter(|&&i| flags[i].0 || flags[i].1) {
                        let fw = flags[i].0.then_some(inner_w);
                        let fh = flags[i].1.then_some(inner_h);
                        let node = build(ctx, child_specs[i], cpath(i), depth + 1, inner_w, fw, fh, inherit_for(i))?;
                        // What fills one side has a size of its own on the other, as a picture's follows its proportions,
                        // and the group holds it: a clipped card around a picture would otherwise be empty.
                        if outer_h.is_none() && !flags[i].1 {
                            inner_h = inner_h.max(node.h);
                        }
                        if outer_w.is_none() && !flags[i].0 {
                            inner_w = inner_w.max(node.w);
                        }
                        built[i] = Some(node);
                    }
                    for &i in &flow {
                        let (fx, fy) = place_frac(flags[i].3.as_deref().unwrap_or("topLeft")).map_err(err)?;
                        if let Some(n) = built[i].as_mut() {
                            n.x = pad[3] + fx * (inner_w - n.w);
                            n.y = pad[0] + fy * (inner_h - n.h);
                        }
                    }
                    w = inner_w + pad[1] + pad[3];
                    h = inner_h + pad[0] + pad[2];
                }
            }
            for (i, f) in flags.iter().enumerate() {
                if f.2 {
                    built[i] =
                        Some(build(ctx, child_specs[i], cpath(i), depth + 1, inner_avail, None, None, inherit_for(i))?);
                }
            }
            ctx.on_plate = was_on_plate;
            for (i, node) in built.iter_mut().enumerate() {
                let (wf, hf, on, place) = &flags[i];
                let Some(node) = node.as_mut().filter(|_| !on) else { continue };
                let edge = |fill: bool, frac: f32| if fill { 0.0 } else { frac };
                (node.slot.place, node.slot.fill) = match kind.as_str() {
                    "stack" | "plate" => ((edge(*wf, cross), 0.0), (*wf, false)),
                    "row" => ((0.0, edge(*hf, cross)), (*wf, *hf)),
                    _ => {
                        let (fx, fy) = place_frac(place.as_deref().unwrap_or("topLeft")).map_err(err)?;
                        ((edge(*wf, fx), edge(*hf, fy)), (*wf, *hf))
                    }
                };
            }
            children = built.into_iter().flatten().collect();
            let stroke = stroke_of(&spec.stroke, spec.stroke_width, 2.0, theme).map_err(err)?;
            let radius = spec.radius.unwrap_or(if kind == "plate" { theme.radius } else { 0.0 });
            let bg = (bg_fill.is_some() || stroke.is_some())
                .then(|| -> Result<ShapeData, String> {
                    let own = bg_fill.unwrap_or([0.0; 4]);
                    let (block, print) = (block_of(&spec.block, own, theme)?, print_of(&spec.print, own, theme)?);
                    let shape = ShapeData::new(rounded_rect(w, h, radius), bg_fill, stroke, dash, true);
                    Ok(ShapeData { fade, block, ..shape }.printed(print))
                })
                .transpose()
                .map_err(err)?;
            let grows = spec.grow == Some(true);
            if grows {
                let (justify, between) = match spec.justify.as_deref() {
                    Some("center") => (0.5, false),
                    Some("end") => (1.0, false),
                    Some("between") => (0.0, true),
                    _ => (0.0, false),
                };
                let axis = match kind.as_str() {
                    "stack" | "plate" => Axis::Down,
                    "row" => Axis::Across,
                    _ => Axis::Over,
                };
                let fixed = [outer_w.map(|ow| ow - pad[1] - pad[3]), outer_h.map(|oh| oh - pad[0] - pad[2])];
                grow = Some(Box::new(Grow { axis, gap, justify, between, fixed, radius }));
            }
            let filled = bg.as_ref().is_some_and(|b| b.fill.is_some_and(|f| f[3] > 0.0));
            shadow = drop_of(&spec.shadow, bg_fill, theme).map_err(err)?;
            content = Content::Container { clip: spec.clip.unwrap_or(grows && filled), bg };
        }
    }
    let pv = match &spec.pivot {
        Some(Pivot::Name(n)) => {
            let (fx, fy) = place_frac(n).map_err(err)?;
            [fx, fy]
        }
        Some(Pivot::Frac(f)) => *f,
        None => pivot_preset.unwrap_or([0.5, 0.5]),
    };
    Ok(LNode {
        index,
        id: spec.id.clone(),
        path,
        kind: kind_name,
        x: 0.0,
        y: 0.0,
        w,
        h,
        content,
        moving: grow.is_some() || children.iter().any(|c| c.moving),
        children,
        motion,
        pivot: (pv[0] * w, pv[1] * h),
        exit_pivot: flip_out.filter(|_| spec.pivot.is_none()).map(|(at, pv)| (at, (pv[0] * w, pv[1] * h))),
        pad,
        grow,
        slot: Slot { presence, ..Slot::default() },
        shadow,
    })
}

type Boxes = HashMap<String, ([f32; 4], Vec<Option<[f32; 4]>>)>;

/// Grows `out` to hold every box inside `n` as laid out, in the coordinates `n` sits in at `ox`, `oy`. What a clipping
/// container holds shows only inside it, so its own box counts and nothing past it.
fn extent(n: &LNode, ox: f32, oy: f32, out: &mut [f32; 4]) {
    if matches!(n.content, Content::Container { clip: true, .. }) {
        return;
    }
    for c in &n.children {
        let (x, y) = (ox + c.x, oy + c.y);
        if !matches!(c.content, Content::Pending(_)) {
            *out = [out[0].min(x), out[1].min(y), out[2].max(x + c.w), out[3].max(y + c.h)];
        }
        extent(c, x, y, out);
    }
}

fn collect_boxes(n: &LNode, ox: f32, oy: f32, out: &mut Boxes) {
    let (ax, ay) = (ox + n.x, oy + n.y);
    if let Some(id) = &n.id {
        let spans = match &n.content {
            Content::Text { tl, .. } => {
                tl.span_box.iter().map(|b| b.map(|b| [ax + b[0], ay + b[1], ax + b[2], ay + b[3]])).collect()
            }
            _ => Vec::new(),
        };
        out.insert(id.clone(), ([ax, ay, ax + n.w, ay + n.h], spans));
    }
    for c in &n.children {
        collect_boxes(c, ax, ay, out);
    }
}

/// The children from `n` down to the node `id`.
fn path_to(n: &LNode, id: &str) -> Option<Vec<usize>> {
    n.children.iter().enumerate().find_map(|(i, c)| {
        if c.id.as_deref() == Some(id) {
            return Some(vec![i]);
        }
        let mut rest = path_to(c, id)?;
        rest.insert(0, i);
        Some(rest)
    })
}

/// Places the paths drawn `on` another node. One on a span an input's new words no longer have draws nothing.
fn resolve_pending(n: &mut LNode, ox: f32, oy: f32, boxes: &Boxes, moves: &SpanMoves) -> Result<(), String> {
    let (ax, ay) = (ox + n.x, oy + n.y);
    let follows: Vec<Option<Vec<usize>>> = n
        .children
        .iter()
        .map(|c| match &c.content {
            Content::Pending(p) => Some(path_to(n, p.on.split('#').next().unwrap_or_default()).unwrap_or_default()),
            _ => None,
        })
        .collect();
    for (c, follow) in n.children.iter_mut().zip(follows) {
        if follow.is_some() {
            c.slot.follow = follow;
        }
        if let Content::Pending(p) = &c.content {
            let (id, span) = match p.on.split_once('#') {
                Some((a, b)) => (a, Some(b.parse::<usize>().map_err(|_| format!("bad span in on \"{}\"", p.on))?)),
                None => (p.on.as_str(), None),
            };
            let (b, spans) = boxes.get(id).ok_or_else(|| format!("on \"{}\" names no node id", p.on))?;
            let span = match (span, moves.get(id)) {
                (Some(s), Some(moved)) => match moved.get(s) {
                    Some(to) => *to,
                    None => return Err(format!("node \"{id}\" has no span {s}")),
                },
                (span, _) => span,
            };
            let target = match span {
                Some(s) => match spans.get(s) {
                    Some(b) => *b,
                    None if moves.contains_key(id) => None,
                    None => return Err(format!("node \"{id}\" has no span {s}")),
                },
                None if p.on.contains('#') => None,
                None => Some(*b),
            };
            let Some(b) = target else {
                c.content = Content::Container { bg: None, clip: false };
                continue;
            };
            let (x0, y0, x1, y1) = (b[0] - p.pad - ax, b[1] - p.pad - ay, b[2] + p.pad - ax, b[3] + p.pad - ay);
            let mut path = parse_d(&p.d)?;
            path.apply_affine(Affine::new([
                (x1 - x0) as f64 / 100.0,
                0.0,
                0.0,
                (y1 - y0) as f64 / 100.0,
                x0 as f64,
                y0 as f64,
            ]));
            let bb = kurbo::Shape::bounding_box(&path);
            c.w = bb.width() as f32;
            c.h = bb.height() as f32;
            c.x = 0.0;
            c.y = 0.0;
            c.pivot = (((bb.x0 + bb.x1) / 2.0) as f32, ((bb.y0 + bb.y1) / 2.0) as f32);
            c.content = Content::Shape(ShapeData {
                blend: p.blend,
                ..ShapeData::new(path, p.fill, p.stroke, p.dash, p.round_cap)
            });
        }
        resolve_pending(c, ax, ay, boxes, moves)?;
    }
    Ok(())
}

/// The canvas a scene is laid out on: whether it is vertical and its title-safe area in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    vertical: bool,
    safe_px: [f32; 4],
}

impl Canvas {
    pub fn of(canvas: &crate::model::Canvas) -> Canvas {
        let area = canvas.title_safe();
        Canvas {
            w: canvas.width.max(1),
            h: canvas.height.max(1),
            vertical: canvas.safe_area().is_some(),
            safe_px: [area.left, area.top, area.right, area.bottom],
        }
    }

    /// Canvas pixels per u.
    pub fn u_px(&self) -> f32 {
        self.w.min(self.h) as f32 / 1080.0 * if self.vertical { VERTICAL_SCALE } else { 1.0 }
    }

    /// The title-safe area in u.
    pub fn safe(&self) -> [f32; 4] {
        self.safe_px.map(|v| v / self.u_px())
    }
}

/// A scene laid out on a canvas: its nodes in u inside the artboard, and the artboard's place on the canvas in u.
pub struct Laid {
    pub root: LNode,
    pub artboard: [f32; 4],
    pub u_px: f32,
    /// How much smaller than laid out the root is drawn, so content too large for the safe area with every text at its
    /// smallest still fits it; 1 when it fits.
    pub fit: f32,
    pub duration: f64,
    /// Laid out from the scene's `portrait` root.
    pub portrait: bool,
    /// How far the video below moves over the scene's time, in u, and how large it is.
    pub push: Option<[Track; 3]>,
    /// Room around the artboard that moves, shadows, blur and overshoot may reach, in u.
    pub margin: f32,
}

/// Paths of the texts of the root `v` a reader takes for one list, each list sharing one size: texts of one kind,
/// role and size that are children of one stack, row or plate, or sit at the same place inside its children, as the
/// text of each row of a dot and a text.
fn lists(v: &Value, path: &str, out: &mut Vec<Vec<String>>) {
    let children = v.get("children").and_then(Value::as_array);
    if matches!(v.get("type").and_then(Value::as_str), Some("stack" | "row" | "plate"))
        && let Some(children) = children
    {
        let mut by_place: BTreeMap<(String, &str, String, u32), Vec<String>> = BTreeMap::new();
        for (i, c) in children.iter().enumerate() {
            let item = format!("{path}.children[{i}]");
            texts_in(c, String::new(), &mut |place, kind, role, size| {
                by_place.entry((place.clone(), kind, role, size.to_bits())).or_default().push(format!("{item}{place}"));
            });
        }
        out.extend(by_place.into_values().filter(|list| list.len() > 1));
    }
    for (i, c) in children.into_iter().flatten().enumerate() {
        lists(c, &format!("{path}.children[{i}]"), out);
    }
}

/// Calls `found` with the place of each text and number in `v`, under `place`, its kind, role and size.
fn texts_in(v: &Value, place: String, found: &mut impl FnMut(String, &'static str, String, f32)) {
    let kind = match v.get("type").and_then(Value::as_str) {
        Some("text") => "text",
        Some("number") => "number",
        _ => {
            for (j, c) in v.get("children").and_then(Value::as_array).into_iter().flatten().enumerate() {
                texts_in(c, format!("{place}.children[{j}]"), found);
            }
            return;
        }
    };
    let name = v.get("role").and_then(Value::as_str).unwrap_or(if kind == "number" { "display" } else { "body" });
    let size = v.get("size").and_then(Value::as_f64).map(|s| s as f32).or(role(name).map(|r| r.size));
    if let Some(size) = size {
        found(place, kind, name.to_owned(), size);
    }
}

/// The lists, joined where a text is in more than one.
fn joined_lists(root: &Value) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    lists(root, "root", &mut found);
    let mut joined: Vec<Vec<String>> = Vec::new();
    for list in found {
        let (shared, apart): (Vec<_>, Vec<_>) = joined.into_iter().partition(|j| j.iter().any(|p| list.contains(p)));
        let mut all: Vec<String> = shared.into_iter().flatten().chain(list).collect();
        all.sort();
        all.dedup();
        joined = apart;
        joined.push(all);
    }
    joined
}

/// The size each text and number was fitted to, by path.
fn fitted(n: &LNode, out: &mut HashMap<String, f32>) {
    match &n.content {
        Content::Text { tl, .. } => {
            out.insert(n.path.clone(), tl.size);
        }
        Content::Number(num) => {
            out.insert(n.path.clone(), num.style.size);
        }
        _ => {}
    }
    for c in &n.children {
        fitted(c, out);
    }
}

fn any_enter(v: &Value) -> bool {
    v.get("enter").is_some() || v.get("children").and_then(|c| c.as_array()).is_some_and(|c| c.iter().any(any_enter))
}

fn collect_numbers(v: &Value, out: &mut HashMap<String, f64>) {
    if v.get("type").and_then(Value::as_str) == Some("number")
        && let Some(id) = v.get("id").and_then(Value::as_str)
    {
        let value = match v.get("value") {
            Some(Value::Array(keys)) => keys.last().and_then(|k| k.get("value")).and_then(Value::as_f64),
            Some(value) => value.as_f64(),
            None => None,
        };
        if let Some(value) = value {
            out.insert(id.to_owned(), value);
        }
    }
    for c in v.get("children").and_then(Value::as_array).into_iter().flatten() {
        collect_numbers(c, out);
    }
}

pub fn lay_out_scene(
    fonts: &mut Fonts,
    scene: &SceneSpec,
    moves: &SpanMoves,
    canvas: &crate::model::Canvas,
    cues: &BTreeMap<String, f64>,
    duration: f64,
    images: &Images,
) -> Result<Laid, String> {
    let canvas = Canvas::of(canvas);
    let portrait = scene.portrait.as_ref().filter(|_| canvas.vertical);
    let artboard: &ArtboardSpec = portrait.and_then(|p| p.artboard.as_ref()).unwrap_or(&scene.artboard);
    let mut root_v = portrait.and_then(|p| p.root.clone()).unwrap_or_else(|| scene.root.clone());
    let clock = Clock { cues, duration };
    let title_safe = canvas.safe();
    let safe = match artboard.area.as_deref() {
        None | Some("safe") => title_safe,
        Some("canvas") => [0.0, 0.0, canvas.w as f32 / canvas.u_px(), canvas.h as f32 / canvas.u_px()],
        Some(o) => return Err(format!("artboard.area: bad area \"{o}\" (safe, canvas)")),
    };
    let inset = [title_safe[1] - safe[1], safe[2] - title_safe[2], safe[3] - title_safe[3], title_safe[0] - safe[0]];
    let (sw, sh) = (safe[2] - safe[0], safe[3] - safe[1]);
    let aw_spec = artboard.w.map(|w| w.clamp(1.0, sw));
    if let Some(o) = root_v.as_object_mut() {
        o.entry("exit").or_insert_with(|| Value::String("fade".into()));
    }
    if !any_enter(&root_v)
        && let Some(o) = root_v.as_object_mut()
    {
        o.insert("enter".into(), Value::String("fade".into()));
    }
    let mut numbers = HashMap::new();
    collect_numbers(&root_v, &mut numbers);
    let mut ctx = Ctx {
        fonts,
        theme: &scene.theme,
        images,
        clock,
        safe: inset,
        on_plate: false,
        ids: Vec::new(),
        numbers,
        nodes: 0,
        chars: 0,
        path_bytes: 0,
        caps: HashMap::new(),
        builds: 0,
    };
    let root_fill = root_v.get("w").and_then(|w| w.as_str()) == Some("fill");
    let forced = if root_fill { Some(aw_spec.unwrap_or(sw)) } else { None };
    let forced_h =
        (root_v.get("h").and_then(|h| h.as_str()) == Some("fill")).then(|| artboard.h.map_or(sh, |h| h.clamp(1.0, sh)));
    let lists = joined_lists(&root_v);
    let mut pass = 0;
    let mut root = loop {
        ctx.back_to(Mark::default());
        ctx.builds = 0;
        let root = build(
            &mut ctx,
            &root_v,
            "root".into(),
            1,
            aw_spec.unwrap_or(sw),
            forced,
            forced_h,
            Inherit { enter: None, exit: None },
        )?;
        pass += 1;
        let mut sizes = HashMap::new();
        fitted(&root, &mut sizes);
        let mut shrunk = false;
        for list in &lists {
            let least = list.iter().filter_map(|p| sizes.get(p)).copied().fold(f32::MAX, f32::min);
            for p in list.iter().filter(|p| sizes.get(*p).is_some_and(|s| *s > least + 0.01)) {
                ctx.caps.insert(p.clone(), least);
                shrunk = true;
            }
        }
        if !shrunk || pass == MAX_LIST_PASSES {
            break root;
        }
    };
    let mut held = [0.0, 0.0, root.w, root.h];
    extent(&root, 0.0, 0.0, &mut held);
    let (hw, hh) = (held[2] - held[0], held[3] - held[1]);
    let fit = if hw > sw + SAFE_SLACK || hh > sh + SAFE_SLACK { (sw / hw).min(sh / hh) } else { 1.0 };
    let (rw, rh) = (hw * fit, hh * fit);
    let aw = aw_spec.unwrap_or(rw).max(rw.min(sw));
    let ah = artboard.h.map(|h| h.clamp(1.0, sh)).unwrap_or(rh).max(rh.min(sh));
    let (fx, fy) = place_frac(&artboard.anchor).map_err(|e| format!("artboard.anchor: {e}"))?;
    let off = artboard.offset.unwrap_or([0.0, 0.0]).map(|o| o.clamp(-MAX_SIDE, MAX_SIDE));
    let ax = safe[0] + fx * (sw - aw) + off[0];
    let ay = safe[1] + fy * (sh - ah) + off[1];
    root.x = fx * (aw - rw) / fit - held[0];
    root.y = fy * (ah - rh) / fit - held[1];
    root.slot.place = (fx, fy);
    let mut boxes = Boxes::new();
    collect_boxes(&root, 0.0, 0.0, &mut boxes);
    let mut holder = LNode {
        index: 0,
        id: None,
        path: String::new(),
        kind: "group",
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        content: Content::Container { bg: None, clip: false },
        moving: root.moving,
        children: vec![root],
        motion: Motion::default(),
        pivot: (0.0, 0.0),
        exit_pivot: None,
        pad: [0.0; 4],
        grow: None,
        slot: Slot::default(),
        shadow: None,
    };
    resolve_pending(&mut holder, 0.0, 0.0, &boxes, moves)?;
    let root = holder.children.pop().expect("the root went in");
    let push = portrait
        .map_or(&scene.push, |p| &p.push)
        .as_ref()
        .map(|p| {
            let along = |a: &Option<AnimSpec>, rest: f64| match a {
                Some(a) if a.keys() > MAX_KEYS => Err(format!("push has more than {MAX_KEYS} keyframes")),
                Some(a) => Clock { cues, duration }.track(a).map_err(|e| format!("push: {e}")),
                None => Ok(Track::constant(rest)),
            };
            Ok::<_, String>([along(&p.x, 0.0)?, along(&p.y, 0.0)?, along(&p.scale, 1.0)?])
        })
        .transpose()?;
    let portrait = portrait.is_some_and(|p| p.root.is_some());
    let margin = super::draw::MARGIN.max((depth::reach(&root) * fit).min(MAX_MARGIN).ceil());
    Ok(Laid { root, artboard: [ax, ay, ax + aw, ay + ah], u_px: canvas.u_px(), fit, duration, portrait, push, margin })
}
