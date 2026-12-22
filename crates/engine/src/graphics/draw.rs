//! Draws a laid-out scene at a scene time into one picture of its artboard, so a fading plate does not show through
//! its own text and the clip's crop, mask and opacity act on the whole graphic.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kurbo::{BezPath, PathEl};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pattern, Pixmap, PixmapPaint, Point, Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

use crate::graphics::anim::{Dir, Steps};
use crate::graphics::depth;
use crate::graphics::grow::{self, Shift};
use crate::graphics::image::Picture;
use crate::graphics::ink;
use crate::graphics::layout::{Blend, Content, ImageContent, LNode, Laid, NumberContent, ShapeData, rounded_rect};
use crate::graphics::text::{Fonts, Run, Shadow, TextLayout, TextRaster, Tiles, lay_out, raster};

/// Room around the artboard that moves, shadows and overshoot may reach, in u.
pub const MARGIN: f32 = 48.0;

/// The text pictures and number layouts drawn so far, by graphic, node, scale and content.
#[derive(Default)]
pub struct TextCache {
    rasters: HashMap<(u64, usize, u32, String), Arc<TextRaster>>,
    numbers: HashMap<(u64, usize, String), Arc<TextLayout>>,
    bytes: usize,
    /// Tilted and blurred nodes drawn flat, by graphic, node and what they show, so a flip only maps them again.
    layers: HashMap<(u64, usize, u64), Arc<depth::Layer>>,
    layer_bytes: usize,
    /// Shadows drawn so far, by graphic, node and how they are drawn, so a fading or moving card reuses its shadow.
    shades: HashMap<(u64, usize, u64), Arc<depth::Shade>>,
    shade_bytes: usize,
}

const MAX_TEXT_CACHE_BYTES: usize = 64 << 20;
const MAX_LAYER_CACHE_BYTES: usize = 64 << 20;
const MAX_SHADE_CACHE_BYTES: usize = 64 << 20;
const MAX_NUMBER_LAYOUTS: usize = 4096;

/// The node's transform into its container at `t`, moved and stretched by `shift` as a growing container makes
/// room, and its opacity.
pub fn local(n: &LNode, t: f64, shift: Shift) -> Option<(Transform, f32)> {
    let m = &n.motion;
    let (sx, sy) = (m.sx(t), m.sy(t));
    if sx.abs() < 1e-4 || sy.abs() < 1e-4 {
        return None;
    }
    let (px, py) = pivot_at(n, t);
    let (x, y) = (n.x + shift.dx, n.y + shift.dy);
    let tf = Transform::from_translate(x + m.x(t) + px, y + m.y(t) + py)
        .pre_concat(Transform::from_rotate(m.rot(t)))
        .pre_concat(Transform::from_scale(sx, sy))
        .pre_translate(-px, -py);
    let stretched = shift.sx != 1.0 || shift.sy != 1.0;
    let tf = if stretched {
        Transform::from_translate(x, y).pre_scale(shift.sx, shift.sy).pre_translate(-x, -y).pre_concat(tf)
    } else {
        tf
    };
    Some((tf, m.opacity(t)))
}

/// The node's pivot at `t` in its own u, where a growing container has it at the size it has then.
pub fn pivot_at(n: &LNode, t: f64) -> (f32, f32) {
    grown_pivot(n, t, n.pivot)
}

/// The point the node tilts about at `t`: a flip out turns about its own edge, while the node still scales and turns
/// about its pivot, so nothing moves when the edge changes.
pub fn tilt_pivot_at(n: &LNode, t: f64) -> (f32, f32) {
    match n.exit_pivot {
        Some((from, pivot)) if t >= from => grown_pivot(n, t, pivot),
        _ => pivot_at(n, t),
    }
}

fn grown_pivot(n: &LNode, t: f64, pivot: (f32, f32)) -> (f32, f32) {
    match n.grow {
        Some(_) if n.w > 0.0 && n.h > 0.0 => {
            let (w, h) = grow::size_at(n, t);
            (pivot.0 / n.w * w, pivot.1 / n.h * h)
        }
        _ => pivot,
    }
}

pub(super) fn map_rect(r: [f32; 4], tf: Transform) -> [f32; 4] {
    let mut pts = [
        Point::from_xy(r[0], r[1]),
        Point::from_xy(r[2], r[1]),
        Point::from_xy(r[0], r[3]),
        Point::from_xy(r[2], r[3]),
    ];
    tf.map_points(&mut pts);
    let mut o = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pts {
        o[0] = o[0].min(p.x);
        o[1] = o[1].min(p.y);
        o[2] = o[2].max(p.x);
        o[3] = o[3].max(p.y);
    }
    o
}

fn union(a: Option<[f32; 4]>, b: [f32; 4]) -> Option<[f32; 4]> {
    Some(match a {
        None => b,
        Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
    })
}

pub(super) fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// The part of a node of size `(w, h)` a wipe shows `p` of the way.
pub(super) fn wipe_rect((w, h): (f32, f32), p: f32, d: Dir) -> [f32; 4] {
    let along = 4.0;
    let across_y = 0.4 * h + 12.0;
    let across_x = 0.4 * w.min(h) + 12.0;
    match d {
        Dir::Left => [-along, -across_y, -along + (w + 2.0 * along) * p, h + across_y],
        Dir::Right => [w + along - (w + 2.0 * along) * p, -across_y, w + along, h + across_y],
        Dir::Top => [-across_x, -along, w + across_x, -along + (h + 2.0 * along) * p],
        Dir::Bottom => [-across_x, h + along - (h + 2.0 * along) * p, w + across_x, h + along],
    }
}

fn reach(shadow: &Option<Shadow>) -> f32 {
    shadow.map_or(0.0, |s| s.reach())
}

fn margin(n: &LNode) -> f32 {
    match &n.content {
        Content::Text { tl, shadow, .. } => tl.size * 0.6 + reach(shadow),
        Content::Number(num) => num.style.size * 0.6 + reach(&num.shadow),
        Content::Shape(s) => s.stroke.map_or(0.0, |(_, w)| w / 2.0) + s.block.map_or(0.0, |b| b.depth) + s.rim + 2.0,
        Content::Container { bg, .. } => {
            bg.as_ref().map_or(0.0, |b| b.stroke.map_or(0.0, |(_, w)| w / 2.0) + b.block.map_or(0.0, |b| b.depth)) + 2.0
        }
        Content::Pending(_) => 0.0,
        Content::Image(img) => img.stroke.map_or(0.0, |(_, w)| w / 2.0) + 2.0,
    }
}

fn blend_mode(blend: Blend) -> BlendMode {
    match blend {
        Blend::Normal => BlendMode::SourceOver,
        Blend::Multiply => BlendMode::Multiply,
        Blend::Screen => BlendMode::Screen,
    }
}

/// How the node's own picture goes onto what is under it.
fn node_blend(n: &LNode) -> BlendMode {
    match &n.content {
        Content::Shape(sd) => blend_mode(sd.blend),
        _ => BlendMode::SourceOver,
    }
}

/// `artboard`, the transform from the artboard to the picture or the canvas, made to draw the root at its fit.
pub(super) fn fitted(artboard: Transform, laid: &Laid) -> Transform {
    if laid.fit < 1.0 { artboard.pre_scale(laid.fit, laid.fit) } else { artboard }
}

pub(super) fn own_box(n: &LNode) -> [f32; 4] {
    if let Content::Shape(s) = &n.content {
        let b = kurbo::Shape::bounding_box(&s.path);
        return [b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32];
    }
    [0.0, 0.0, n.w, n.h]
}

/// The node's own box at `t`, the size a growing container has then.
fn box_at(n: &LNode, t: f64) -> [f32; 4] {
    match n.grow {
        Some(_) => {
            let (w, h) = grow::size_at(n, t);
            [0.0, 0.0, w, h]
        }
        None => own_box(n),
    }
}

fn leaf_count(n: &LNode) -> usize {
    let own = match &n.content {
        Content::Container { bg, .. } => usize::from(bg.is_some()),
        _ => 1,
    } + usize::from(n.shadow.is_some());
    own + n.children.iter().map(leaf_count).sum::<usize>()
}

pub(super) fn to_path(p: &BezPath) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for el in p.elements() {
        match *el {
            PathEl::MoveTo(a) => pb.move_to(a.x as f32, a.y as f32),
            PathEl::LineTo(a) => pb.line_to(a.x as f32, a.y as f32),
            PathEl::QuadTo(a, b) => pb.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32),
            PathEl::CurveTo(a, b, c) => {
                pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, c.x as f32, c.y as f32)
            }
            PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

/// The part of a shape's outline from `ts` to `te` of its length.
fn trimmed(sd: &ShapeData, ts: f32, te: f32) -> Option<Path> {
    let (s, e) = (ts * sd.total, te * sd.total);
    if e - s < 0.05 {
        return None;
    }
    let mut pb = PathBuilder::new();
    let mut off = 0.0;
    for pl in &sd.polys {
        let len = pl.cum[pl.cum.len() - 1];
        let (a, b) = ((s - off).max(0.0), (e - off).min(len));
        if b > a {
            let at = |d: f32| -> (f32, f32) {
                let i = pl.cum.partition_point(|&c| c < d).clamp(1, pl.pts.len() - 1);
                let (c0, c1) = (pl.cum[i - 1], pl.cum[i]);
                let f = if c1 > c0 { (d - c0) / (c1 - c0) } else { 0.0 };
                let (p0, p1) = (pl.pts[i - 1], pl.pts[i]);
                (p0.0 + (p1.0 - p0.0) * f, p0.1 + (p1.1 - p0.1) * f)
            };
            let p = at(a);
            pb.move_to(p.0, p.1);
            for (i, c) in pl.cum.iter().enumerate() {
                if *c > a && *c < b {
                    pb.line_to(pl.pts[i].0, pl.pts[i].1);
                }
            }
            let q = at(b);
            pb.line_to(q.0, q.1);
            if pl.closed && a <= 0.0 && b >= len {
                pb.close();
            }
        }
        off += len;
    }
    pb.finish()
}

fn paint(c: [f32; 4], op: f32) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color(Color::from_rgba(c[0], c[1], c[2], (c[3] * op).clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT));
    p
}

/// `c` thinning out to nothing towards `side` along a smooth curve, so its end shows no edge.
fn faded(c: [f32; 4], op: f32, b: Rect, side: Dir) -> Option<Shader<'static>> {
    const STOPS: u8 = 12;
    let stops = (0..=STOPS)
        .map(|i| {
            let p = i as f32 / STOPS as f32;
            let left = 1.0 - p * p * (3.0 - 2.0 * p);
            let color = Color::from_rgba(c[0], c[1], c[2], (c[3] * op * left).clamp(0.0, 1.0));
            GradientStop::new(p, color.unwrap_or(Color::TRANSPARENT))
        })
        .collect();
    let (from, to) = match side {
        Dir::Left => ((b.right(), 0.0), (b.left(), 0.0)),
        Dir::Right => ((b.left(), 0.0), (b.right(), 0.0)),
        Dir::Top => ((0.0, b.bottom()), (0.0, b.top())),
        Dir::Bottom => ((0.0, b.top()), (0.0, b.bottom())),
    };
    LinearGradient::new(from.into(), to.into(), stops, SpreadMode::Pad, Transform::identity())
}

fn draw_shape(sd: &ShapeData, trim: (f32, f32), world: Transform, op: f32, target: &mut Pixmap) {
    let paint = |c: [f32; 4], op: f32| Paint { blend_mode: blend_mode(sd.blend), ..paint(c, op) };
    if let Some(fill) = sd.fill
        && let Some(p) = to_path(&sd.path)
    {
        let mut inked = paint(fill, op);
        if let Some(shader) = sd.fade.and_then(|side| faded(fill, op, p.bounds(), side)) {
            inked.shader = shader;
        }
        let under = sd.under.as_ref().and_then(|(path, color)| Some((ink::path_of(path)?, *color)));
        if let Some(b) = &sd.block
            && let Some(whole) = ink::path_of(&ink::joined(&sd.path, sd.under.as_ref().map(|(path, _)| path)))
        {
            let stroke = sd.stroke.map_or(0.0, |(_, w)| w);
            ink::draw_block(&whole, stroke, b, world, op, target);
        }
        if sd.rim > 0.0
            && let Some(whole) = ink::path_of(&ink::joined(&sd.path, sd.under.as_ref().map(|(path, _)| path)))
        {
            ink::draw_rim(&whole, sd.rim, sd.stroke.map_or(0.0, |(_, w)| w), world, op, target);
        }
        if let Some((path, color)) = &under {
            target.fill_path(path, &paint(*color, op), FillRule::Winding, world, None);
        }
        let printed = under.as_ref().map(|(path, _)| path);
        let dots = sd.dots.as_ref().and_then(ink::path_of);
        if let (Some(print), Some(path)) = (&sd.print, printed) {
            ink::draw_print(path, print, dots.as_ref(), world, op, target);
        }
        target.fill_path(&p, &inked, FillRule::Winding, world, None);
        if let (Some(print), None) = (&sd.print, printed) {
            ink::draw_print(&p, print, dots.as_ref(), world, op, target);
        }
    }
    if let Some((c, w)) = sd.stroke {
        let full = trim.0 <= 0.0001 && trim.1 >= 0.9999;
        let p = if full { to_path(&sd.path) } else { trimmed(sd, trim.0, trim.1) };
        if let Some(p) = p {
            let stroke = Stroke {
                width: w,
                line_cap: if sd.round_cap { LineCap::Round } else { LineCap::Butt },
                line_join: LineJoin::Round,
                dash: sd.dash.and_then(|[on, off]| StrokeDash::new(vec![on.max(0.01), off], 0.0)),
                ..Default::default()
            };
            target.stroke_path(&p, &paint(c, op), &stroke, world, None);
        }
    }
}

/// The picture's part the node shows, in its box of `w` by `h` u with its corners, from the halved copy nearest the
/// size it is drawn at, so a picture zoomed in reads at the file's full resolution.
fn draw_image(img: &ImageContent, pic: &Picture, (w, h): (f32, f32), world: Transform, op: f32, target: &mut Pixmap) {
    let full = &pic.levels[0];
    let (fw, fh) = (full.width() as f32, full.height() as f32);
    let (sw, sh) = ((img.src[2] - img.src[0]) * fw, (img.src[3] - img.src[1]) * fh);
    let px_per_u = (world.sx * world.sy - world.kx * world.ky).abs().sqrt();
    let per_source = px_per_u * w / sw.max(1e-3);
    let level =
        if per_source >= 1.0 { 0 } else { ((1.0 / per_source).log2().floor() as usize).min(pic.levels.len() - 1) };
    let lv = &pic.levels[level];
    let (kx, ky) = (lv.width() as f32 / fw, lv.height() as f32 / fh);
    let pattern_tf =
        Transform::from_scale(w / sw / kx, h / sh / ky).pre_translate(-img.src[0] * fw * kx, -img.src[1] * fh * ky);
    let quality = if per_source > 1.0 { FilterQuality::Bicubic } else { FilterQuality::Bilinear };
    let shader: Shader = Pattern::new(lv.as_ref(), SpreadMode::Pad, quality, op.clamp(0.0, 1.0), pattern_tf);
    let paint = Paint { shader, anti_alias: true, ..Default::default() };
    if let Some(p) = to_path(&rounded_rect(w, h, img.radius)) {
        target.fill_path(&p, &paint, FillRule::Winding, world, None);
    }
}

fn blit(target: &mut Pixmap, pix: &Pixmap, tf: Transform, op: f32) {
    let mut tf = tf;
    let mut quality = FilterQuality::Bilinear;
    if (tf.sx - 1.0).abs() < 1e-4 && (tf.sy - 1.0).abs() < 1e-4 && tf.kx.abs() < 1e-6 && tf.ky.abs() < 1e-6 {
        tf.tx = tf.tx.round();
        tf.ty = tf.ty.round();
        quality = FilterQuality::Nearest;
    }
    let paint = PixmapPaint { opacity: op.clamp(0.0, 1.0), blend_mode: BlendMode::SourceOver, quality };
    target.draw_pixmap(0, 0, pix.as_ref(), &paint, tf, None);
}

pub struct Painter<'a> {
    pub laid: &'a Laid,
    pub key: u64,
    pub fonts: &'a mut Fonts,
    pub cache: &'a mut TextCache,
    /// Picture pixels per u.
    pub px: f32,
    /// The pictures of the image nodes that can be drawn, by asset id.
    pub images: &'a HashMap<String, Arc<Picture>>,
}

impl Painter<'_> {
    /// The artboard with its margin at scene time `t`, `px` pixels per u.
    pub fn draw(&mut self, t: f64) -> Option<Pixmap> {
        let (a, margin) = (self.laid.artboard, self.laid.margin);
        let w = ((a[2] - a[0] + 2.0 * margin) * self.px).ceil().max(1.0) as u32;
        let h = ((a[3] - a[1] + 2.0 * margin) * self.px).ceil().max(1.0) as u32;
        let mut target = Pixmap::new(w, h)?;
        if (0.0..self.laid.duration).contains(&t) {
            let tf = fitted(Transform::from_scale(self.px, self.px).pre_translate(margin, margin), self.laid);
            let shift = grow::root_shift(&self.laid.root, t);
            self.draw_node(&self.laid.root, t, tf, 1.0, shift, &mut target);
        }
        Some(target)
    }

    fn bounds(&self, n: &LNode, t: f64, world: Transform) -> Option<[f32; 4]> {
        let m = margin(n) + n.shadow.map_or(0.0, |s| s.reach());
        let b = box_at(n, t);
        let mut acc = match &n.content {
            Content::Container { bg: None, .. } => None,
            _ => Some(map_rect([b[0] - m, b[1] - m, b[2] + m, b[3] + m], world)),
        };
        let shifts = grow::shifts(n, t);
        for (i, c) in n.children.iter().enumerate() {
            if let Some((ltf, _)) = local(c, t, grow::nth(&shifts, i))
                && let Some(cb) = self.bounds(c, t, world.pre_concat(ltf))
            {
                acc = union(acc, depth::spread(c, t, world.pre_concat(ltf), cb));
            }
        }
        acc
    }

    fn draw_node(&mut self, n: &LNode, t: f64, parent: Transform, op_parent: f32, shift: Shift, target: &mut Pixmap) {
        let Some((ltf, lop)) = local(n, t, shift) else { return };
        let op = op_parent * lop;
        if op < 0.002 {
            return;
        }
        let world = parent.pre_concat(ltf);
        if depth::deep(n, t, world) {
            self.draw_deep(n, t, world, op, target);
            return;
        }
        self.draw_flat(n, t, world, op, target);
    }

    /// Draws a tilted or blurred node flat into a picture of its own, then blurs and tilts that onto `target`.
    fn draw_deep(&mut self, n: &LNode, t: f64, flat: Transform, op: f32, target: &mut Pixmap) {
        let Some(b) = self.bounds(n, t, flat) else { return };
        let blur = depth::blur_px(n, t, flat).unwrap_or(0.0);
        let b = [b[0] - 3.0 * blur, b[1] - 3.0 * blur, b[2] + 3.0 * blur, b[3] + 3.0 * blur];
        let warp = depth::warp_of(n, t, flat);
        let size = (target.width() as f32, target.height() as f32);
        let Some(place) = depth::Place::new(b, warp.as_ref(), blur, size) else { return };
        let into = place.draw_into(flat);
        let mut h = std::hash::DefaultHasher::new();
        [into.sx, into.kx, into.ky, into.sy, into.tx, into.ty].map(quantize).hash(&mut h);
        place.size.hash(&mut h);
        shown(n, t, &mut h);
        let key = (self.key, n.index, h.finish());
        // The picture is the same wherever the node has moved to; where it goes is this frame's.
        let layer = match self.cache.layers.get(&key) {
            Some(layer) => layer.clone(),
            None => {
                let Some(mut layer) = depth::Layer::new(&place) else { return };
                self.draw_flat(n, t, into, 1.0, &mut layer.pix);
                let layer = Arc::new(layer);
                if self.cache.layer_bytes + layer.bytes() > MAX_LAYER_CACHE_BYTES {
                    self.cache.layers.clear();
                    self.cache.layer_bytes = 0;
                }
                self.cache.layer_bytes += layer.bytes();
                self.cache.layers.insert(key, layer.clone());
                layer
            }
        };
        layer.finish(&place, target, warp.as_ref(), blur, op);
    }

    /// Draws the node's shadow under what it fills.
    fn draw_shadow(&mut self, n: &LNode, t: f64, world: Transform, op: f32, target: &mut Pixmap) {
        let Some(d) = &n.shadow else { return };
        if d.color[3] * op < 0.002 {
            return;
        }
        let (whole, fraction) = depth::shade_place(world);
        let mut h = std::hash::DefaultHasher::new();
        [world.sx, world.kx, world.ky, world.sy].map(quantize).hash(&mut h);
        fraction.hash(&mut h);
        if n.grow.is_some() {
            let size = grow::size_at(n, t);
            [size.0, size.1].map(quantize).hash(&mut h);
        }
        let key = (self.key, n.index, h.finish());
        let shade = match self.cache.shades.get(&key) {
            Some(shade) => shade.clone(),
            None => {
                let Some(shade) = depth::outline(n, t).and_then(|path| depth::shade(&path, world, fraction, d)) else {
                    return;
                };
                let shade = Arc::new(shade);
                let bytes = shade.pix.data().len();
                if self.cache.shade_bytes + bytes > MAX_SHADE_CACHE_BYTES {
                    self.cache.shades.clear();
                    self.cache.shade_bytes = 0;
                }
                self.cache.shade_bytes += bytes;
                self.cache.shades.insert(key, shade.clone());
                shade
            }
        };
        shade.lay(target, whole, op);
    }

    fn draw_flat(&mut self, n: &LNode, t: f64, world: Transform, op: f32, target: &mut Pixmap) {
        let clipped = matches!(n.content, Content::Container { clip: true, .. });
        let (Some((p, _)), false, Some(_)) = (n.motion.wipe(t), clipped, n.shadow) else {
            return self.draw_flat_with(n, t, world, op, target, true);
        };
        // A wipe cuts what the node shows, not its shadow, which comes in with it. Both go into one picture, so the
        // node's opacity reaches them once, as it does when the wipe is over.
        let Some(b) = self.bounds(n, t, world) else { return };
        // The shadow is laid by the node's overall scale, which a node squeezed one way does not have in `bounds`.
        let r = n.shadow.map_or(0.0, |s| s.reach()) * depth::scale_of(world);
        let b = intersect(
            [b[0] - r, b[1] - r, b[2] + r, b[3] + r],
            [0.0, 0.0, target.width() as f32, target.height() as f32],
        );
        let (bx, by) = (b[0].floor() as i32, b[1].floor() as i32);
        let (bw, bh) = (b[2].ceil() as i32 - bx, b[3].ceil() as i32 - by);
        if bw <= 0 || bh <= 0 {
            return;
        }
        let Some(mut whole) = Pixmap::new(bw as u32, bh as u32) else { return };
        let lw = Transform::from_translate(-bx as f32, -by as f32).pre_concat(world);
        self.draw_shadow(n, t, lw, p, &mut whole);
        self.draw_flat_with(n, t, lw, 1.0, &mut whole, false);
        let paint = PixmapPaint { opacity: op, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Nearest };
        target.draw_pixmap(bx, by, whole.as_ref(), &paint, Transform::identity(), None);
    }

    /// Draws the node flat; `shadow` is false when its shadow is already under it.
    #[allow(clippy::too_many_arguments)]
    fn draw_flat_with(&mut self, n: &LNode, t: f64, world: Transform, op: f32, target: &mut Pixmap, shadow: bool) {
        let wipe = n.motion.wipe(t);
        let size = grow::size_at(n, t);
        let (clip, clip_path) = match &n.content {
            Content::Container { clip: true, .. } => (true, grow::background(n, t).map(|b| b.path.clone())),
            _ => (false, None),
        };
        let need_layer = wipe.is_some() || clip || (op < 0.999 && leaf_count(n) > 1);
        if !need_layer {
            if shadow {
                self.draw_shadow(n, t, world, op, target);
            }
            self.draw_content(n, t, world, op, target);
            return;
        }
        if clip && shadow {
            self.draw_shadow(n, t, world, op * wipe.map_or(1.0, |(p, _)| p), target);
        }
        let mut region: Option<[f32; 4]> = None;
        if clip {
            region = Some(map_rect([0.0, 0.0, size.0, size.1], world));
        }
        if let Some((p, d)) = wipe {
            let r = map_rect(wipe_rect(size, p, d), world);
            region = Some(region.map_or(r, |a| intersect(a, r)));
        }
        let b = match (region, self.bounds(n, t, world)) {
            (Some(r), Some(sb)) => intersect(r, sb),
            (Some(r), None) => r,
            (None, Some(b)) => b,
            (None, None) => return,
        };
        let b = intersect(b, [0.0, 0.0, target.width() as f32, target.height() as f32]);
        let (bx, by) = (b[0].floor() as i32, b[1].floor() as i32);
        let (bw, bh) = (b[2].ceil() as i32 - bx, b[3].ceil() as i32 - by);
        if bw <= 0 || bh <= 0 {
            return;
        }
        let Some(mut layer) = Pixmap::new(bw as u32, bh as u32) else { return };
        let off = Transform::from_translate(-bx as f32, -by as f32);
        let lw = off.pre_concat(world);
        if !clip && shadow {
            self.draw_shadow(n, t, lw, 1.0, &mut layer);
        }
        self.draw_content(n, t, lw, 1.0, &mut layer);
        if clip && let Some(mut mask) = Mask::new(bw as u32, bh as u32) {
            let p = clip_path
                .as_ref()
                .and_then(to_path)
                .or_else(|| Rect::from_ltrb(0.0, 0.0, size.0.max(0.01), size.1.max(0.01)).map(PathBuilder::from_rect));
            if let Some(p) = p {
                mask.fill_path(&p, FillRule::Winding, true, lw);
            }
            layer.apply_mask(&mask);
        }
        if let Some((p, d)) = wipe
            && let Some(mut mask) = Mask::new(bw as u32, bh as u32)
        {
            let r = wipe_rect(size, p, d);
            if let Some(rect) = Rect::from_ltrb(r[0], r[1], r[2].max(r[0] + 0.001), r[3]) {
                mask.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, true, lw);
            }
            layer.apply_mask(&mask);
        }
        let paint = PixmapPaint { opacity: op, blend_mode: node_blend(n), quality: FilterQuality::Nearest };
        target.draw_pixmap(bx, by, layer.as_ref(), &paint, Transform::identity(), None);
    }

    fn draw_content(&mut self, n: &LNode, t: f64, world: Transform, op: f32, target: &mut Pixmap) {
        match &n.content {
            Content::Container { .. } => {
                if let Some(bg) = grow::background(n, t) {
                    draw_shape(&bg, (0.0, 1.0), world, op, target);
                }
                let shifts = grow::shifts(n, t);
                for (i, c) in n.children.iter().enumerate() {
                    self.draw_node(c, t, world, op, grow::nth(&shifts, i), target);
                }
            }
            Content::Text { tl, shadow, .. } => self.draw_text(n, tl, *shadow, t, world, op, target, String::new()),
            Content::Number(num) => {
                let s = num.fmt.format(n.motion.value(t, num.base));
                let key = (self.key, n.index, s.clone());
                let tl = match self.cache.numbers.get(&key) {
                    Some(tl) => tl.clone(),
                    None => {
                        if self.cache.numbers.len() >= MAX_NUMBER_LAYOUTS {
                            self.cache.numbers.clear();
                        }
                        let run = [Run { text: s.clone(), color: num.color, weight: num.weight }];
                        let tl = Arc::new(lay_out(self.fonts, &run, &num.style, 1e6, None));
                        self.cache.numbers.insert(key, tl.clone());
                        tl
                    }
                };
                let dx = (num.reserved - tl.w) * num.align;
                if let Some(roll) = n.motion.roll.as_ref().filter(|r| t < r.end(rolling(&s))) {
                    self.draw_rolling(n, num, &tl, roll, t, world.pre_translate(dx, 0.0), op, target);
                    return;
                }
                self.draw_text(n, &tl, num.shadow, t, world.pre_translate(dx, 0.0), op, target, s);
            }
            Content::Shape(sd) => draw_shape(sd, n.motion.trim(t), world, op, target),
            Content::Pending(_) => {}
            Content::Image(img) => {
                if let Some(pic) = self.images.get(&img.asset_id) {
                    draw_image(img, pic, (n.w, n.h), world, op, target);
                }
                if let Some((c, w)) = img.stroke
                    && let Some(p) = to_path(&rounded_rect(n.w, n.h, img.radius))
                {
                    let stroke = Stroke { width: w, line_join: LineJoin::Round, ..Default::default() };
                    target.stroke_path(&p, &paint(c, op), &stroke, world, None);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        n: &LNode,
        tl: &TextLayout,
        shadow: Option<Shadow>,
        t: f64,
        world: Transform,
        op: f32,
        target: &mut Pixmap,
        content: String,
    ) {
        let sc = (world.sx * world.sy - world.kx * world.ky).abs().sqrt();
        let ratio = sc / self.px;
        let factor = if ratio <= 1.0001 { 1.0 } else { 2f32.powf(ratio.log2().ceil()).min(8.0) };
        let rs = self.px * factor;
        let words = n.motion.words.clone();
        let tiles = match (&words, &n.motion.lines) {
            (Some(_), _) => Tiles::Words,
            (None, Some(_)) => Tiles::Lines,
            (None, None) => Tiles::Whole,
        };
        let key = (self.key, n.index, rs.to_bits(), content);
        let r = match self.cache.rasters.get(&key) {
            Some(r) => r.clone(),
            None => {
                let r = Arc::new(raster(self.fonts, tl, rs, shadow, tiles));
                let bytes = r.pix.data().len() + r.tiles.iter().map(|(_, _, p)| p.data().len()).sum::<usize>();
                if self.cache.bytes + bytes > MAX_TEXT_CACHE_BYTES {
                    self.cache.rasters.clear();
                    self.cache.bytes = 0;
                }
                self.cache.bytes += bytes;
                self.cache.rasters.insert(key, r.clone());
                r
            }
        };
        let inv = 1.0 / rs;
        if let Some(lines) = n.motion.lines.as_ref().filter(|l| tiles == Tiles::Lines && !l.rests(r.tiles.len(), t)) {
            for (i, (tx, ty, tile)) in r.tiles.iter().enumerate() {
                let at = world.pre_scale(inv, inv).pre_translate(*tx as f32 - r.ox, *ty as f32 - r.oy);
                through_window(target, tile, lines.line(i, t), at, op);
            }
            return;
        }
        match words.filter(|w| t < w.end(tl.words.len())) {
            Some(wr) => {
                for (i, (tx, ty, tile)) in r.tiles.iter().enumerate() {
                    let (dy, wop) = wr.word(i, t);
                    if wop < 0.003 {
                        continue;
                    }
                    let tf = world
                        .pre_translate(0.0, dy)
                        .pre_scale(inv, inv)
                        .pre_translate(*tx as f32 - r.ox, *ty as f32 - r.oy);
                    blit(target, tile, tf, op * wop);
                }
            }
            None => blit(target, &r.pix, world.pre_scale(inv, inv).pre_translate(-r.ox, -r.oy), op),
        }
    }

    /// A number whose digits turn into place: each digit's wheel shows through a window as high as the line, and what
    /// is not a digit rises in with the first of them.
    #[allow(clippy::too_many_arguments)]
    fn draw_rolling(
        &mut self,
        n: &LNode,
        num: &NumberContent,
        tl: &TextLayout,
        roll: &Steps,
        t: f64,
        world: Transform,
        op: f32,
        target: &mut Pixmap,
    ) {
        let rs = self.px * (depth::scale_of(world) / self.px).max(1.0).log2().ceil().exp2().min(8.0);
        let inv = 1.0 / rs;
        let text: String = tl.runs.iter().map(|r| r.text.as_str()).collect();
        let shown = ((t - roll.start) / (roll.dur * 0.3)).clamp(0.0, 1.0) as f32;
        if shown <= 0.0 {
            return;
        }
        let mut digit = 0;
        for g in &tl.glyphs {
            let Some(c) = text[g.glyph.start..].chars().next().filter(|c| !c.is_whitespace()) else { continue };
            let x = g.glyph.x + g.dx;
            let put = |painter: &mut Self, c: char, below: f32, target: &mut Pixmap| {
                let r = painter.character(n, num, c, rs);
                let Some((tx, ty, tile)) = r.tiles.first() else { return };
                let at =
                    world.pre_translate(x, 0.0).pre_scale(inv, inv).pre_translate(*tx as f32 - r.ox, *ty as f32 - r.oy);
                through_window(target, tile, below, at, op * shown);
            };
            match c.to_digit(10) {
                Some(d) => {
                    let (top, next) = wheel(d, roll.left(digit, t));
                    put(self, char::from_digit(top, 10).unwrap_or(c), -next, target);
                    if next > 0.0 {
                        put(self, char::from_digit((top + 1) % 10, 10).unwrap_or(c), 1.0 - next, target);
                    }
                    digit += 1;
                }
                None => put(self, c, roll.left(0, t) as f32, target),
            }
        }
    }

    /// One character of a number in its look, cut to its line.
    fn character(&mut self, n: &LNode, num: &NumberContent, c: char, rs: f32) -> Arc<TextRaster> {
        let key = (self.key, n.index, rs.to_bits(), format!("wheel {c}"));
        if let Some(r) = self.cache.rasters.get(&key) {
            return r.clone();
        }
        let run = [Run { text: c.to_string(), color: num.color, weight: num.weight }];
        let tl = lay_out(self.fonts, &run, &num.style, 1e6, None);
        let r =
            Arc::new(raster(self.fonts, &tl, rs, num.shadow.map(|s| Shadow { color: [0.0; 4], ..s }), Tiles::Digits));
        self.cache.bytes += r.pix.data().len() + r.tiles.iter().map(|(_, _, p)| p.data().len()).sum::<usize>();
        self.cache.rasters.insert(key, r.clone());
        r
    }
}

/// How many digits of `s` turn.
fn rolling(s: &str) -> usize {
    s.chars().filter(char::is_ascii_digit).count()
}

/// The digit a counter's wheel ending on `digit` shows at the top of its window, `left` of its turns still to go, and
/// how far the next one has come in.
fn wheel(digit: u32, left: f64) -> (u32, f32) {
    const TURNS: f64 = 10.0;
    let at = digit as f64 + 20.0 - left * TURNS;
    ((at.floor() as u32) % 10, at.fract() as f32)
}

/// Draws the part of `tile` that shows in the window it fills at rest, moved by `below` of its height.
fn through_window(target: &mut Pixmap, tile: &Pixmap, below: f32, at: Transform, op: f32) {
    let h = tile.height() as i32;
    let dy = (below * h as f32).round() as i32;
    if dy.abs() >= h {
        return;
    }
    if dy == 0 {
        return blit(target, tile, at, op);
    }
    let shown = tiny_skia::IntRect::from_xywh(0, (-dy).max(0), tile.width(), (h - dy.abs()) as u32);
    if let Some(part) = shown.and_then(|rect| tile.clone_rect(rect)) {
        blit(target, &part, at.pre_translate(0.0, dy.max(0) as f32), op);
    }
}

/// What a frame of the scene shows at `t`, as a hash: frames where nothing moves hash the same, so their picture is
/// drawn once.
pub fn signature(laid: &Laid, t: f64) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    let inside = (0.0..laid.duration).contains(&t);
    inside.hash(&mut h);
    if inside {
        state(&laid.root, t, grow::root_shift(&laid.root, t), &mut h);
    }
    h.finish()
}

fn quantize(v: f32) -> i32 {
    (v * 1024.0).round() as i32
}

fn state(n: &LNode, t: f64, shift: Shift, h: &mut impl Hasher) {
    let Some((tf, op)) = local(n, t, shift) else {
        0u8.hash(h);
        return;
    };
    [tf.sx, tf.kx, tf.ky, tf.sy, tf.tx, tf.ty, op].map(quantize).hash(h);
    [n.motion.tilt_x(t), n.motion.tilt_y(t), n.motion.blur(t)].map(quantize).hash(h);
    if op < 0.002 {
        return;
    }
    shown(n, t, h);
}

/// What the node shows at `t` besides its own place, opacity, tilt and blur.
fn shown(n: &LNode, t: f64, h: &mut impl Hasher) {
    if let Some((p, d)) = n.motion.wipe(t) {
        (quantize(p), d as u8).hash(h);
    }
    let (ts, te) = n.motion.trim(t);
    (quantize(ts), quantize(te)).hash(h);
    if let Content::Number(num) = &n.content {
        let s = num.fmt.format(n.motion.value(t, num.base));
        if let Some(roll) = n.motion.roll.as_ref().filter(|r| t < r.end(rolling(&s))) {
            for i in 0..rolling(&s) {
                quantize(roll.left(i, t) as f32 * 64.0).hash(h);
            }
        }
        s.hash(h);
    }
    if let (Some(lines), Content::Text { tl, .. }) = (&n.motion.lines, &n.content) {
        for i in 0..tl.baselines.len() {
            quantize(lines.line(i, t)).hash(h);
        }
    }
    if let (Some(w), Content::Text { tl, .. }) = (&n.motion.words, &n.content) {
        for i in 0..tl.words.len() {
            let (dy, op) = w.word(i, t);
            (quantize(dy), quantize(op)).hash(h);
        }
    }
    if n.grow.is_some() {
        let size = grow::size_at(n, t);
        (quantize(size.0), quantize(size.1)).hash(h);
    }
    let shifts = grow::shifts(n, t);
    for (i, c) in n.children.iter().enumerate() {
        state(c, t, grow::nth(&shifts, i), h);
    }
}
