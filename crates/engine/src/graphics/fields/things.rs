//! What stands in a colour field: a drawing of parts in a box of 0 to 100, each in a tone of its field's own colour,
//! moved by expressions and by what its beats change. A number, an outline or a colour that two beats give differently
//! passes from one to the other.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use kurbo::{BezPath, PathEl, Shape as _};
use serde::Deserialize;
use serde_json::Value;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash, Transform,
};

use crate::graphics::anim::Clock;
use crate::graphics::draw::to_path;
use crate::graphics::layout::rounded_rect;
use crate::graphics::text::{Fonts, Run, TextStyle, lay_out, raster};
use crate::graphics::three::expr::{Num, NumSpec, Vars};

pub type Rgb = [f32; 3];

const MAX_PARTS: usize = 200;
const MAX_COPIES: usize = 200;
const MAX_DEPTH: usize = 4;

/// The drawings an agent names instead of drawing them, written as it would write its own.
static LIBRARY: LazyLock<BTreeMap<String, Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("library.json")).expect("the bundled drawings"));

pub fn names() -> String {
    LIBRARY.keys().map(String::as_str).chain(["eye"]).collect::<Vec<_>>().join(", ")
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct PartSpec {
    id: Option<String>,
    d: Option<String>,
    rect: Option<Vec<NumSpec>>,
    circle: Option<Vec<NumSpec>>,
    text: Option<String>,
    value: Option<NumSpec>,
    size: Option<NumSpec>,
    parts: Option<Vec<Value>>,
    tone: Option<Value>,
    stroke: Option<NumSpec>,
    trim: Option<NumSpec>,
    x: Option<NumSpec>,
    y: Option<NumSpec>,
    turn: Option<NumSpec>,
    scale: Option<NumSpec>,
    scale_x: Option<NumSpec>,
    scale_y: Option<NumSpec>,
    pivot: Option<Vec<NumSpec>>,
    count: Option<usize>,
    opacity: Option<NumSpec>,
    inside: Option<String>,
    #[serde(rename = "if")]
    shown: Option<NumSpec>,
}

#[derive(Clone, Debug)]
enum Shape {
    Path(BezPath),
    Rect(Vec<Num>),
    Circle(Vec<Num>),
    Text { text: String, value: Option<Num>, size: Num },
    Group(Vec<Part>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    /// The colour of the field's text, then that much of it over the field.
    Text(f32),
    Accent,
    Field,
    Shade,
    Plain(Rgb),
}

#[derive(Clone, Debug)]
struct Part {
    id: Option<String>,
    shape: Shape,
    tone: Tone,
    stroke: Option<Num>,
    trim: Option<Num>,
    x: Num,
    y: Num,
    turn: Num,
    scale: Num,
    scale_x: Num,
    scale_y: Num,
    pivot: Option<Vec<Num>>,
    count: usize,
    inside: Option<String>,
    shown: Num,
}

/// A drawing as one beat has it.
#[derive(Clone, Debug)]
pub enum Drawing {
    Parts(Parts),
    Eye,
}

#[derive(Clone, Debug)]
pub struct Parts(Vec<Part>);

/// The colours a drawing on a field is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub field: Rgb,
    pub text: Rgb,
    pub accent: Rgb,
    pub paper: Rgb,
}

pub fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

impl Tones {
    fn of(&self, tone: Tone) -> Rgb {
        match tone {
            Tone::Text(k) => mix(self.field, self.text, k),
            Tone::Accent => self.accent,
            Tone::Field => self.field,
            Tone::Shade => mix(self.field, [0.0; 3], 0.3),
            Tone::Plain(c) => c,
        }
    }
}

fn tone_of(spec: Option<&Value>, palette: &dyn Fn(&str) -> Option<Rgb>) -> Result<Tone, String> {
    let Some(spec) = spec else { return Ok(Tone::Text(1.0)) };
    let name = spec.as_str().map(str::to_owned).unwrap_or_else(|| spec.to_string());
    Ok(match name.as_str() {
        "1" => Tone::Text(1.0),
        "2" => Tone::Text(0.62),
        "3" => Tone::Text(0.3),
        "accent" => Tone::Accent,
        "field" => Tone::Field,
        "shade" => Tone::Shade,
        name => Tone::Plain(palette(name).ok_or_else(|| {
            format!("unknown tone {spec} (1, 2, 3, accent, field, shade, dark, main, light or #RRGGBB)")
        })?),
    })
}

struct Reader<'a> {
    clock: &'a Clock<'a>,
    palette: &'a dyn Fn(&str) -> Option<Rgb>,
    parts: usize,
}

impl Reader<'_> {
    fn part(&mut self, value: &Value, path: &str, depth: usize) -> Result<Part, String> {
        self.parts += 1;
        if self.parts > MAX_PARTS || depth > MAX_DEPTH {
            return Err(format!("{path}: a drawing has at most {MAX_PARTS} parts, {MAX_DEPTH} deep; use count"));
        }
        let spec = PartSpec::deserialize(value).map_err(|e| format!("{path}: {e}"))?;
        let num = |spec: &Option<NumSpec>, or: f64| match spec {
            Some(spec) => Num::of(spec, self.clock).map_err(|e| format!("{path}: {e}")),
            None => Ok(Num::Const(or)),
        };
        let nums = |list: &[NumSpec], least: usize, most: usize, what: &str| {
            if !(least..=most).contains(&list.len()) {
                return Err(format!("{path}: {what}"));
            }
            list.iter().map(|n| Num::of(n, self.clock).map_err(|e| format!("{path}: {e}"))).collect()
        };
        let given = [spec.d.is_some(), spec.rect.is_some(), spec.circle.is_some(), spec.parts.is_some()];
        let written = spec.text.is_some() || spec.value.is_some();
        if given.iter().filter(|g| **g).count() + usize::from(written) != 1 {
            return Err(format!("{path}: give one of d, rect, circle, text, value or parts"));
        }
        let shape = if let Some(d) = &spec.d {
            Shape::Path(BezPath::from_svg(d).map_err(|e| format!("{path}: bad path d: {e}"))?)
        } else if let Some(rect) = &spec.rect {
            Shape::Rect(nums(rect, 4, 5, "rect is [left, top, width, height, radius]")?)
        } else if let Some(circle) = &spec.circle {
            Shape::Circle(nums(circle, 3, 4, "circle is [x, y, radius] or [x, y, radius across, radius down]")?)
        } else if let Some(parts) = &spec.parts {
            let parts = parts.iter().enumerate();
            Shape::Group(
                parts.map(|(k, p)| self.part(p, &format!("{path}.parts[{k}]"), depth + 1)).collect::<Result<_, _>>()?,
            )
        } else {
            let value = spec.value.as_ref().map(|_| num(&spec.value, 0.0)).transpose()?;
            Shape::Text { text: spec.text.clone().unwrap_or_default(), value, size: num(&spec.size, 30.0)? }
        };
        Ok(Part {
            shape,
            tone: tone_of(spec.tone.as_ref(), self.palette).map_err(|e| format!("{path}: {e}"))?,
            stroke: spec.stroke.as_ref().map(|_| num(&spec.stroke, 0.0)).transpose()?,
            trim: spec.trim.as_ref().map(|_| num(&spec.trim, 1.0)).transpose()?,
            // Words stand with their middle at x and y; another part is moved by them.
            x: num(&spec.x, if written { 50.0 } else { 0.0 })?,
            y: num(&spec.y, if written { 50.0 } else { 0.0 })?,
            turn: num(&spec.turn, 0.0)?,
            scale: num(&spec.scale, 1.0)?,
            scale_x: num(&spec.scale_x, 1.0)?,
            scale_y: num(&spec.scale_y, 1.0)?,
            pivot: spec.pivot.as_deref().map(|p| nums(p, 2, 2, "pivot is [x, y]")).transpose()?,
            count: spec.count.unwrap_or(1).clamp(1, MAX_COPIES),
            inside: spec.inside,
            // Nothing here is see-through: a part shows or does not.
            shown: if spec.shown.is_some() { num(&spec.shown, 1.0)? } else { num(&spec.opacity, 1.0)? },
            id: spec.id,
        })
    }
}

/// The parts of a list with those of the ready drawings it names among them.
fn with_ready(list: &[Value], path: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::with_capacity(list.len());
    for part in list {
        match part {
            Value::String(name) => {
                let ready = LIBRARY.get(name).and_then(Value::as_array);
                out.extend_from_slice(ready.ok_or_else(|| format!("{path}: no drawing \"{name}\" ({})", names()))?);
            }
            part => out.push(part.clone()),
        }
    }
    Ok(out)
}

/// Reads what a `draw` says: the name of a drawing, an SVG path or a list of parts.
pub fn read(spec: &Value, path: &str, clock: &Clock, palette: &dyn Fn(&str) -> Option<Rgb>) -> Result<Drawing, String> {
    let mut reader = Reader { clock, palette, parts: 0 };
    let joined;
    let parts = match spec {
        Value::String(name) if name == "eye" => return Ok(Drawing::Eye),
        Value::String(name) => LIBRARY
            .get(name)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{path}: no drawing \"{name}\" ({}); draw it as a list of parts", names()))?,
        Value::Array(list) if !list.is_empty() => {
            joined = with_ready(list, path)?;
            &joined
        }
        _ => return Err(format!("{path}: draw is a name ({}) or a list of parts", names())),
    };
    let parts = parts.iter().enumerate();
    let parts = parts.map(|(k, p)| reader.part(p, &format!("{path}[{k}]"), 0)).collect::<Result<_, _>>()?;
    Ok(Drawing::Parts(Parts(parts)))
}

/// One thing in several beats and how much of each it is now; the shares add up to 1.
pub type Mixed<'a, T> = [(&'a T, f32)];

fn blend(of: &Mixed<Part>, pick: impl Fn(&Part) -> &Num, vars: &Vars) -> f32 {
    of.iter().map(|(part, k)| pick(part).at(vars) * k).sum()
}

fn blend_option(of: &Mixed<Part>, pick: impl Fn(&Part) -> Option<&Num>, or: f32, vars: &Vars) -> Option<f32> {
    of.iter()
        .any(|(p, _)| pick(p).is_some())
        .then(|| of.iter().map(|(part, k)| pick(part).map_or(or, |n| n.at(vars)) * k).sum())
}

/// The outline between those of several beats when they are drawn with the same commands, else the strongest one's.
fn blend_path(paths: &[(&BezPath, f32)]) -> BezPath {
    let main = paths.iter().max_by(|a, b| a.1.total_cmp(&b.1)).expect("a part has an outline").0;
    let alike = |other: &BezPath| {
        let same = |(a, b): (&PathEl, &PathEl)| std::mem::discriminant(a) == std::mem::discriminant(b);
        other.elements().len() == main.elements().len() && other.elements().iter().zip(main.elements()).all(same)
    };
    if paths.len() == 1 || !paths.iter().all(|(p, _)| alike(p)) {
        return main.clone();
    }
    let at = |k: usize, pick: &dyn Fn(&PathEl) -> kurbo::Point| {
        paths.iter().fold(kurbo::Point::ZERO, |sum, (p, share)| {
            let q = pick(&p.elements()[k]);
            kurbo::Point::new(sum.x + q.x * *share as f64, sum.y + q.y * *share as f64)
        })
    };
    fn point(el: &PathEl, which: usize) -> kurbo::Point {
        match (*el, which) {
            (PathEl::MoveTo(p) | PathEl::LineTo(p), _) => p,
            (PathEl::QuadTo(a, _), 0) | (PathEl::CurveTo(a, _, _), 0) => a,
            (PathEl::QuadTo(_, b), _) | (PathEl::CurveTo(_, b, _), 1) => b,
            (PathEl::CurveTo(_, _, c), _) => c,
            (PathEl::ClosePath, _) => kurbo::Point::ZERO,
        }
    }
    let elements = main.elements().iter().enumerate().map(|(k, el)| {
        let p = |which: usize| at(k, &|el| point(el, which));
        match el {
            PathEl::MoveTo(_) => PathEl::MoveTo(p(0)),
            PathEl::LineTo(_) => PathEl::LineTo(p(0)),
            PathEl::QuadTo(..) => PathEl::QuadTo(p(0), p(1)),
            PathEl::CurveTo(..) => PathEl::CurveTo(p(0), p(1), p(2)),
            PathEl::ClosePath => PathEl::ClosePath,
        }
    });
    elements.collect()
}

fn list(of: &Mixed<Part>, vars: &Vars, pick: impl Fn(&Shape) -> Option<&Vec<Num>>, len: usize) -> Vec<f32> {
    (0..len)
        .map(|n| of.iter().map(|(p, k)| pick(&p.shape).and_then(|l| l.get(n)).map_or(0.0, |v| v.at(vars)) * k).sum())
        .collect()
}

pub struct Painter<'a> {
    pub fonts: &'a mut Fonts,
    pub family: &'a str,
    pub tones: Tones,
}

fn solid(c: Rgb) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    paint.set_color_rgba8(byte(c[0]), byte(c[1]), byte(c[2]), 255);
    paint
}

/// What tells a part from the others of its drawing in every beat: its id, else its place.
#[derive(PartialEq, Clone, Copy)]
enum Key<'a> {
    Named(&'a str),
    At(usize),
}

fn key_of(k: usize, part: &Part) -> Key<'_> {
    part.id.as_deref().map_or(Key::At(k), Key::Named)
}

/// The parts of all beats in the order they are drawn: a new one right after the one it follows in its beat.
fn keys<'a>(of: &[(Vec<&'a Part>, f32)]) -> Vec<Key<'a>> {
    let mut out: Vec<Key> = Vec::new();
    for (parts, _) in of {
        let mut at = 0;
        for (k, part) in parts.iter().enumerate() {
            let key = key_of(k, part);
            match out.iter().position(|o| *o == key) {
                Some(there) => at = there + 1,
                None => {
                    out.insert(at, key);
                    at += 1;
                }
            }
        }
    }
    out
}

impl Painter<'_> {
    /// Draws the drawing whose box of 0 to 100 `world` puts on `target`.
    pub fn draw(&mut self, of: &Mixed<Parts>, vars: &Vars, world: Transform, target: &mut Pixmap) {
        let of: Vec<(Vec<&Part>, f32)> = of.iter().map(|(p, k)| (p.0.iter().collect(), *k)).collect();
        self.parts(&of, vars, world, None, target);
    }

    fn parts(
        &mut self,
        of: &[(Vec<&Part>, f32)],
        vars: &Vars,
        world: Transform,
        mask: Option<&Mask>,
        target: &mut Pixmap,
    ) {
        for key in keys(of) {
            // A part a beat adds or leaves out grows from nothing and shrinks to it.
            let there: Vec<(&Part, f32)> = of
                .iter()
                .filter_map(|(parts, share)| {
                    Some((*parts.iter().enumerate().find(|(k, p)| key_of(*k, p) == key)?.1, *share))
                })
                .filter(|(_, s)| *s > 0.0)
                .collect();
            let shown: f32 = there.iter().map(|(_, share)| share).sum();
            if shown < 1e-3 {
                continue;
            }
            let mixed: Vec<(&Part, f32)> = there.iter().map(|(p, share)| (*p, share / shown)).collect();
            let inside = mixed.iter().max_by(|a, b| a.1.total_cmp(&b.1)).and_then(|(p, _)| p.inside.clone());
            let clip = inside.and_then(|id| {
                let mut holder: Vec<(&Part, f32)> = Vec::new();
                for (parts, share) in of {
                    holder.extend(parts.iter().find(|p| p.id.as_deref() == Some(&id)).map(|p| (*p, *share)));
                }
                let all: f32 = holder.iter().map(|h| h.1).sum();
                holder.iter_mut().for_each(|h| h.1 /= all.max(1e-6));
                (all > 0.0).then_some(holder)
            });
            let count = mixed.iter().map(|(p, _)| p.count).max().unwrap_or(1);
            for i in 0..count {
                let vars =
                    if count > 1 { Vars { i: i as f64, n: count as f64, parent: vars.i, ..*vars } } else { *vars };
                if blend(&mixed, |p| &p.shown, &vars) < 0.5 {
                    continue;
                }
                let holder = clip.as_ref().and_then(|holder| {
                    let path = self.outline(holder, &vars)?;
                    let mut mask = Mask::new(target.width(), target.height())?;
                    mask.fill_path(
                        &path,
                        FillRule::Winding,
                        true,
                        world.pre_concat(local(holder, &vars, 1.0, path.bounds())),
                    );
                    Some(mask)
                });
                self.part(&mixed, &vars, world, shown, holder.as_ref().or(mask), target);
            }
        }
    }

    fn outline(&self, of: &Mixed<Part>, vars: &Vars) -> Option<tiny_skia::Path> {
        match &of.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0.shape {
            Shape::Path(_) => {
                let paths: Vec<(&BezPath, f32)> = of
                    .iter()
                    .filter_map(|(p, k)| if let Shape::Path(path) = &p.shape { Some((path, *k)) } else { None })
                    .collect();
                to_path(&blend_path(&paths))
            }
            Shape::Rect(_) => {
                let r = list(of, vars, |s| if let Shape::Rect(l) = s { Some(l) } else { None }, 5);
                if r[2] <= 0.01 || r[3] <= 0.01 {
                    return None;
                }
                let radius = r[4].clamp(0.0, r[2].min(r[3]) / 2.0);
                to_path(&rounded_rect(r[2], r[3], radius))?.transform(Transform::from_translate(r[0], r[1]))
            }
            Shape::Circle(_) => {
                let c = list(of, vars, |s| if let Shape::Circle(l) = s { Some(l) } else { None }, 4);
                let (rx, ry) = (c[2], if c[3] > 0.0 { c[3] } else { c[2] });
                if rx <= 0.01 || ry <= 0.01 {
                    return None;
                }
                PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(c[0] - rx, c[1] - ry, c[0] + rx, c[1] + ry)?)
            }
            Shape::Text { .. } | Shape::Group(_) => None,
        }
    }

    fn part(
        &mut self,
        of: &Mixed<Part>,
        vars: &Vars,
        world: Transform,
        shown: f32,
        mask: Option<&Mask>,
        target: &mut Pixmap,
    ) {
        let main = of.iter().max_by(|a, b| a.1.total_cmp(&b.1)).expect("a part is in a beat").0;
        let color = of.iter().fold([0.0; 3], |sum, (p, k)| {
            let c = self.tones.of(p.tone);
            std::array::from_fn(|i| sum[i] + c[i] * k)
        });
        match &main.shape {
            Shape::Group(_) => {
                let world = world.pre_concat(local(of, vars, shown, whole()));
                let groups: Vec<(Vec<&Part>, f32)> = of
                    .iter()
                    .filter_map(|(p, k)| {
                        if let Shape::Group(parts) = &p.shape { Some((parts.iter().collect(), *k)) } else { None }
                    })
                    .collect();
                self.parts(&groups, vars, world, mask, target);
            }
            Shape::Text { text, .. } => {
                let number = |p: &Part| if let Shape::Text { value, .. } = &p.shape { value.clone() } else { None };
                let value = of
                    .iter()
                    .any(|(p, _)| number(p).is_some())
                    .then(|| of.iter().map(|(p, k)| number(p).map_or(0.0, |n| n.at(vars)) * k).sum::<f32>().round());
                let text = value.map_or(text.clone(), |v| format!("{v:.0}{text}"));
                let size: f32 = of
                    .iter()
                    .map(|(p, k)| if let Shape::Text { size, .. } = &p.shape { size.at(vars) * k } else { 0.0 })
                    .sum();
                let world = world.pre_translate(-50.0, -50.0).pre_concat(local(of, vars, shown, whole()));
                self.words(&text, size.clamp(1.0, 200.0), color, world, mask, target);
            }
            _ => {
                let Some(path) = self.outline(of, vars) else { return };
                let world = world.pre_concat(local(of, vars, shown, path.bounds()));
                let width = blend_option(of, |p| p.stroke.as_ref(), 0.0, vars);
                let Some(width) = width else {
                    target.fill_path(&path, &solid(color), FillRule::Winding, world, mask);
                    return;
                };
                let trim = blend_option(of, |p| p.trim.as_ref(), 1.0, vars).map(|k| k.clamp(0.0, 1.0));
                if width <= 0.0 || trim.is_some_and(|k| k <= 0.0) {
                    return;
                }
                let dash = trim.filter(|k| *k < 1.0).and_then(|k| {
                    let all = length(&path);
                    StrokeDash::new(vec![(all * k).max(0.01), all + 1.0], 0.0)
                });
                let stroke =
                    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, dash, ..Default::default() };
                target.stroke_path(&path, &solid(color), &stroke, world, mask);
            }
        }
    }

    /// Words centred on the middle of the box.
    fn words(&mut self, text: &str, size: f32, color: Rgb, world: Transform, mask: Option<&Mask>, target: &mut Pixmap) {
        let px = (world.sx * world.sy - world.kx * world.ky).abs().sqrt();
        if text.is_empty() || size * px < 2.0 {
            return;
        }
        // Laid out at the size it is drawn, where the font keeps its hinting and its spacing.
        let style = super::style(self.family, size * px, 1.0);
        let run = Run { text: text.to_owned(), color: [color[0], color[1], color[2], 1.0], weight: 640 };
        let laid = lay_out(self.fonts, &[run], &TextStyle { max_lines: 1, ellipsis: false, ..style }, 1e5, None);
        let drawn = raster(self.fonts, &laid, 1.0, None, false);
        let at = world
            .pre_translate(50.0, 50.0)
            .pre_scale(1.0 / px, 1.0 / px)
            .pre_translate(-laid.w / 2.0 - drawn.ox, -laid.h / 2.0 - drawn.oy);
        let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        target.draw_pixmap(0, 0, drawn.pix.as_ref(), &paint, at, mask);
    }
}

fn whole() -> tiny_skia::Rect {
    tiny_skia::Rect::from_ltrb(0.0, 0.0, 100.0, 100.0).expect("the box of a drawing")
}

fn local(of: &Mixed<Part>, vars: &Vars, shown: f32, bounds: tiny_skia::Rect) -> Transform {
    let own = [bounds.x() + bounds.width() / 2.0, bounds.y() + bounds.height() / 2.0];
    let pivot = of.iter().fold([0.0; 2], |sum, (p, k)| {
        let at = p.pivot.as_ref().map_or(own, |p| [p[0].at(vars), p[1].at(vars)]);
        [sum[0] + at[0] * k, sum[1] + at[1] * k]
    });
    let scale = blend(of, |p| &p.scale, vars) * shown;
    let (sx, sy) = (blend(of, |p| &p.scale_x, vars) * scale, blend(of, |p| &p.scale_y, vars) * scale);
    Transform::from_translate(blend(of, |p| &p.x, vars) + pivot[0], blend(of, |p| &p.y, vars) + pivot[1])
        .pre_rotate(blend(of, |p| &p.turn, vars))
        .pre_scale(sx, sy)
        .pre_translate(-pivot[0], -pivot[1])
}

fn length(path: &tiny_skia::Path) -> f32 {
    let mut bez = BezPath::new();
    for segment in path.segments() {
        let p = |p: tiny_skia::Point| kurbo::Point::new(p.x as f64, p.y as f64);
        match segment {
            tiny_skia::PathSegment::MoveTo(a) => bez.move_to(p(a)),
            tiny_skia::PathSegment::LineTo(a) => bez.line_to(p(a)),
            tiny_skia::PathSegment::QuadTo(a, b) => bez.quad_to(p(a), p(b)),
            tiny_skia::PathSegment::CubicTo(a, b, c) => bez.curve_to(p(a), p(b), p(c)),
            tiny_skia::PathSegment::Close => bez.close_path(),
        }
    }
    bez.perimeter(0.1) as f32
}

/// An eye `w` wide round (x, y): how far `open`, where it looks (-1 to 1 each way), its white, its iris and its lid.
pub struct Eye {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub open: f32,
    pub look: [f32; 2],
    pub white: Rgb,
    pub iris: Rgb,
    pub lid: Rgb,
    pub pupil: Rgb,
}

pub fn eye(e: &Eye, world: Transform, target: &mut Pixmap) {
    let (x, y, w) = (e.x, e.y, e.w);
    let h = w * 0.3;
    let lx = |k: f32| x - w / 2.0 + w * k;
    let (upper, lower) = (|k: f32| y - 4.0 * h * k * (1.0 - k), |k: f32| y + 4.0 * h * k * (1.0 - k));
    let rnd = |n: f32| ((n * 127.1 + 311.7).sin() * 43758.547).rem_euclid(1.0);
    let mut fill = |build: &dyn Fn(&mut PathBuilder), color: Rgb, alpha: f32, mask: Option<&Mask>| {
        let mut path = PathBuilder::new();
        build(&mut path);
        let Some(path) = path.finish() else { return };
        let mut paint = solid(color);
        paint.shader.apply_opacity(alpha);
        target.fill_path(&path, &paint, FillRule::EvenOdd, world, mask);
    };
    for i in 0..9 {
        let k = (i + 1) as f32 / 10.0;
        let (a, l) = ((k - 0.5) * 1.5, w * (0.105 + 0.045 * (k * std::f32::consts::PI).sin()));
        let raised = e.open > 0.5;
        let (from, way) = if raised { (upper(k) + 2.0, -1.0) } else { (lower(k) - 2.0, 1.0) };
        fill(
            &|p| {
                p.move_to(lx(k) - w * 0.013, from);
                p.line_to(lx(k) + a.sin() * l, from + way * a.cos() * l * (e.open - 0.5).abs() * 2.0);
                p.line_to(lx(k) + w * 0.013, from);
                p.close();
            },
            e.lid,
            1.0,
            None,
        );
    }
    let almond = |p: &mut PathBuilder| {
        p.move_to(x - w / 2.0, y);
        p.quad_to(x, y - h * 2.0, x + w / 2.0, y);
        p.quad_to(x, y + h * 2.0, x - w / 2.0, y);
        p.close();
    };
    fill(&almond, e.white, 1.0, None);
    let mut path = PathBuilder::new();
    almond(&mut path);
    let (Some(path), Some(mut mask)) = (path.finish(), Mask::new(target.width(), target.height())) else { return };
    mask.fill_path(&path, FillRule::Winding, true, world);
    let mut fill = |build: &dyn Fn(&mut PathBuilder), color: Rgb, alpha: f32| {
        let mut path = PathBuilder::new();
        build(&mut path);
        let Some(path) = path.finish() else { return };
        let mut paint = solid(color);
        paint.shader.apply_opacity(alpha);
        target.fill_path(&path, &paint, FillRule::EvenOdd, world, Some(&mask));
    };
    let (ix, iy, r) = (x + e.look[0] * w * 0.2, y + e.look[1] * w * 0.09, w * 0.205);
    fill(&|p| p.push_circle(ix, iy, r), e.iris, 1.0);
    fill(
        &|p| {
            p.push_circle(ix, iy, r);
            p.push_circle(ix, iy, r * 0.86);
        },
        e.pupil,
        0.3,
    );
    for i in 0..30 {
        let n = i as f32;
        let a = n / 30.0 * std::f32::consts::TAU + rnd(n) * 0.08;
        let (near, far) = (r * (0.56 + 0.12 * rnd(n + 3.0)), r * (0.8 + 0.1 * rnd(n + 9.0)));
        fill(
            &|p| {
                p.move_to(ix + (a - 0.035).cos() * near, iy + (a - 0.035).sin() * near);
                p.line_to(ix + a.cos() * far, iy + a.sin() * far);
                p.line_to(ix + (a + 0.035).cos() * near, iy + (a + 0.035).sin() * near);
                p.close();
            },
            e.pupil,
            0.42,
        );
    }
    fill(&|p| p.push_circle(ix, iy, w * 0.098), e.pupil, 1.0);
    fill(&|p| p.push_circle(ix + w * 0.052, iy - w * 0.056, w * 0.03), [1.0; 3], 1.0);
    fill(&|p| p.push_circle(ix - w * 0.05, iy + w * 0.055, w * 0.012), [1.0; 3], 0.55);
    let mut cover = |open: f32, color: Rgb, alpha: f32| {
        fill(
            &|p| {
                p.move_to(x - w / 2.0 - 2.0, y - h * 2.2);
                p.line_to(x - w / 2.0 - 2.0, y);
                for i in 0..=16 {
                    let k = i as f32 / 16.0;
                    let (shut, wide) = (lower(k) + 1.0, upper(k) - 1.0);
                    p.line_to(lx(k), shut + (wide - shut) * open);
                }
                p.line_to(x + w / 2.0 + 2.0, y - h * 2.2);
                p.close();
            },
            color,
            alpha,
        );
    };
    let open = 0.9 * e.open;
    cover(open - 0.13 * e.open, e.pupil, 0.2);
    cover(open, e.lid, 1.0);
}
