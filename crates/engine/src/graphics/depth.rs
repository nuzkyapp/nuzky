//! Depth of motion graphics: a drop shadow under a filled node, a tilt into the picture and a blur. tiny-skia draws
//! flat, so a tilted or blurred node is drawn flat into a picture of its own first; a blur blurs that picture, and a
//! tilt maps it onto the frame through the tilt's perspective, sampled from smaller copies where it is foreshortened.

use std::sync::OnceLock;

use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, IntSize, Paint, Path, Pixmap, PixmapPaint, Point, Transform,
};

use super::layout::{Content, LNode};

/// How far the viewer is from a tilted node, in its u: the larger, the flatter the perspective.
pub const PERSPECTIVE: f32 = 1400.0;
/// Bounds a shadow from any file stays within, in u.
pub const MAX_SHADOW_BLUR: f32 = 200.0;
pub const MAX_SHADOW_OFFSET: f32 = 200.0;
pub const MAX_BLUR: f64 = 200.0;
/// A tilt this small in degrees moves the corners of an 800 u card less than a pixel even at 4K, so it is drawn flat.
const MIN_TILT: f32 = 0.05;
/// A blur this small in pixels does not show.
const MIN_BLUR_PX: f32 = 0.3;
/// The most a tilted node's picture is drawn larger so the part nearest the viewer stays sharp.
const MAX_SUPERSAMPLE: f32 = 2.0;
/// The largest side of the picture a tilted or blurred node is drawn into.
const MAX_LAYER_SIDE: f32 = 8192.0;
/// The most samples a pixel of a tilted picture takes along the direction it is foreshortened in.
const MAX_TAPS: usize = 4;
/// The most smaller copies a tilted picture is sampled from.
const MAX_MIPS: usize = 10;

/// A drop shadow: offset and blur in the node's u, the blur as a CSS box-shadow's, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub color: [f32; 4],
}

/// The shadow `"shadow": true` gives: soft and below, so a card reads as lifted off the picture.
pub const DROP: Drop = Drop { x: 0.0, y: 14.0, blur: 36.0, color: [0.0, 0.0, 0.0, 0.42] };

impl Drop {
    /// How far past the node's outline the shadow reaches, in its u.
    pub fn reach(&self) -> f32 {
        self.blur * 1.5 + self.x.abs().max(self.y.abs())
    }
}

/// How far past its box a node and what it holds may draw because of shadows, blur and tilt, in u.
pub fn reach(n: &LNode) -> f32 {
    let blur = n.motion.blur.iter().flat_map(|t| t.values()).fold(0.0f64, f64::max) as f32 * 3.0;
    let own = n.shadow.map_or(0.0, |s| s.reach()).max(blur);
    let flat = n.children.iter().map(reach).fold(own, f32::max);
    flat + tilted(n, flat)
}

/// The step between the angles the room for a tilt is measured at, in degrees.
const TILT_STEP: f32 = 3.0;

/// How far past the node's box, grown by `flat`, its tilt can bring the nearer edge, in u. It is measured over every
/// angle the tilt passes through, not at moments of the scene: the nearer edge reaches furthest partway through a
/// turn, and an ease that overshoots goes a little past the keyframes.
fn tilted(n: &LNode, flat: f32) -> f32 {
    // The angles the tracks pass through between two scene times, a little past their keyframes.
    let range = |tracks: &[super::anim::Track], from: f64, to: f64| {
        let (lo, hi) = tracks.iter().fold((0.0f64, 0.0f64), |(lo, hi), track| {
            let inside = track.keys.iter().filter(|k| k.0 >= from && k.0 <= to).map(|k| k.1);
            let values: Vec<f64> = inside.chain([track.at(from), track.at(to)]).collect();
            (lo + values.iter().copied().fold(0.0, f64::min), hi + values.iter().copied().fold(0.0, f64::max))
        });
        // An ease that overshoots goes past either end of the turn, also past zero when the node comes to rest.
        let past = 0.15 * (hi - lo);
        ((lo - past).max(-89.0) as f32, (hi + past).min(89.0) as f32)
    };
    let steps = |(lo, hi): (f32, f32)| {
        let count = ((hi - lo) / TILT_STEP).ceil().max(1.0) as usize;
        (0..=count).map(move |i| lo + (hi - lo) * i as f32 / count as f32)
    };
    // A flip out turns about its own edge from its start on; before it the node tilts about its pivot.
    let always = (f64::NEG_INFINITY, f64::INFINITY);
    let spans = match n.exit_pivot {
        Some((from, pivot)) => vec![(n.pivot, always.0, from), (pivot, from, always.1)],
        None => vec![(n.pivot, always.0, always.1)],
    };
    let b = [-flat, -flat, n.w + flat, n.h + flat];
    let mut most = 0.0f32;
    for (pivot, from, to) in spans {
        let (x, y) = (range(&n.motion.tilt_x, from, to), range(&n.motion.tilt_y, from, to));
        if x == (0.0, 0.0) && y == (0.0, 0.0) {
            continue;
        }
        let at_pivot = Transform::from_translate(pivot.0, pivot.1);
        for tilt_x in steps(x) {
            for tilt_y in steps(y) {
                if let Some(o) = warp(at_pivot, (tilt_x, tilt_y)).and_then(|w| w.map_rect(b)) {
                    most = most.max(b[0] - o[0]).max(b[1] - o[1]).max(o[2] - b[2]).max(o[3] - b[3]);
                }
            }
        }
    }
    most
}

/// A projective map of the plane, row by row: x' = (a x + b y + c) / (g x + h y + i), y' = (d x + e y + f) / (…).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warp(pub [f32; 9]);

impl Warp {
    pub fn affine(t: Transform) -> Warp {
        Warp([t.sx, t.kx, t.tx, t.ky, t.sy, t.ty, 0.0, 0.0, 1.0])
    }

    /// `self` after `other`: a point goes through `other` first.
    pub fn then(&self, other: &Warp) -> Warp {
        let (a, b) = (&self.0, &other.0);
        Warp(std::array::from_fn(|k| {
            let (r, c) = (k / 3, k % 3);
            (0..3).map(|j| a[r * 3 + j] * b[j * 3 + c]).sum()
        }))
    }

    pub fn invert(&self) -> Option<Warp> {
        let m = &self.0;
        let c = [
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ];
        let det = m[0] * c[0] + m[1] * c[3] + m[2] * c[6];
        (det.abs() > 1e-12 && det.is_finite()).then(|| Warp(c.map(|v| v / det)))
    }

    /// The point's homogeneous weight: how much farther than the plane it is drawn on, 1 on it.
    pub fn weight(&self, x: f32, y: f32) -> f32 {
        self.0[6] * x + self.0[7] * y + self.0[8]
    }

    /// Where the point goes, or `None` when it goes behind the viewer.
    pub fn map(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let m = &self.0;
        let w = self.weight(x, y);
        (w > 1e-3).then(|| ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w))
    }

    /// The box around where the rectangle goes, or `None` when part of it goes behind the viewer.
    pub fn map_rect(&self, r: [f32; 4]) -> Option<[f32; 4]> {
        let mut o = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[0], r[3]), (r[2], r[3])] {
            let (px, py) = self.map(x, y)?;
            o = [o[0].min(px), o[1].min(py), o[2].max(px), o[3].max(py)];
        }
        Some(o)
    }
}

/// The node's tilt at `t` in degrees about its horizontal and vertical axes, when it has one.
pub fn tilt(n: &LNode, t: f64) -> Option<(f32, f32)> {
    let (x, y) = (n.motion.tilt_x(t), n.motion.tilt_y(t));
    (x.abs() > MIN_TILT || y.abs() > MIN_TILT).then_some((x, y))
}

/// A tilt about the origin of the node's own plane, in perspective: `tilt_x` tips its top edge away from the viewer,
/// `tilt_y` its right edge.
fn perspective((tilt_x, tilt_y): (f32, f32)) -> Warp {
    let (st, ct) = tilt_x.to_radians().sin_cos();
    let (sp, cp) = tilt_y.to_radians().sin_cos();
    let d = PERSPECTIVE;
    Warp([cp, st * sp, 0.0, 0.0, ct, 0.0, sp / d, -st * cp / d, 1.0])
}

/// The tilt as a map of the coordinates the node is drawn in: `at_pivot` takes the node's pivot, unscaled, to them.
pub fn warp(at_pivot: Transform, tilt: (f32, f32)) -> Option<Warp> {
    let w = Warp::affine(at_pivot);
    Some(w.then(&perspective(tilt)).then(&w.invert()?))
}

/// The node's tilt at `t` as a map of the coordinates `flat`, its transform without the tilt, draws it in.
pub fn warp_of(n: &LNode, t: f64, flat: Transform) -> Option<Warp> {
    let tilt = tilt(n, t)?;
    let (px, py) = super::draw::tilt_pivot_at(n, t);
    warp(flat.pre_translate(px, py), tilt)
}

/// How blurred the node is at `t` in the pixels of `world`, when it shows.
pub fn blur_px(n: &LNode, t: f64, world: Transform) -> Option<f32> {
    let px = n.motion.blur(t) * scale_of(world);
    (px >= MIN_BLUR_PX).then_some(px)
}

pub fn scale_of(tf: Transform) -> f32 {
    (tf.sx * tf.sy - tf.kx * tf.ky).abs().sqrt()
}

/// Whether the node is drawn through a picture of its own because it is tilted or blurred at `t`.
pub fn deep(n: &LNode, t: f64, world: Transform) -> bool {
    tilt(n, t).is_some() || blur_px(n, t, world).is_some()
}

/// `b`, the box a node draws in with transform `flat`, grown by its blur and taken through its tilt.
pub fn spread(n: &LNode, t: f64, flat: Transform, b: [f32; 4]) -> [f32; 4] {
    let r = blur_px(n, t, flat).map_or(0.0, |px| px * 3.0);
    let b = [b[0] - r, b[1] - r, b[2] + r, b[3] + r];
    match warp_of(n, t, flat) {
        Some(w) => w.map_rect(b).unwrap_or(b),
        None => b,
    }
}

/// How much larger than drawn flat the tilt shows any corner of `b`, from 1 to `MAX_SUPERSAMPLE`.
fn magnification(w: &Warp, b: [f32; 4]) -> f32 {
    let mut most: f32 = 1.0;
    for (x, y) in [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])] {
        let weight = w.weight(x, y);
        if weight > 1e-3 {
            most = most.max(1.0 / weight);
        }
    }
    most.min(MAX_SUPERSAMPLE)
}

/// Where the picture of a tilted or blurred node goes: the part `b` of the coordinates it is drawn in, from `origin`,
/// `scale` pixels to each of theirs. It moves with the node; the picture is the same wherever it is.
#[derive(Clone, Copy)]
pub struct Place {
    pub origin: (f32, f32),
    pub scale: f32,
    pub size: (u32, u32),
}

impl Place {
    /// The place for `b` of what `target` shows of the node, or `None` when nothing of it shows.
    pub fn new(b: [f32; 4], warp: Option<&Warp>, blur: f32, target: (f32, f32)) -> Option<Place> {
        let room = match warp {
            Some(_) => [-target.0, -target.1, 2.0 * target.0, 2.0 * target.1],
            None => [-3.0 * blur, -3.0 * blur, target.0 + 3.0 * blur, target.1 + 3.0 * blur],
        };
        let b = [b[0].max(room[0]), b[1].max(room[1]), b[2].min(room[2]), b[3].min(room[3])];
        let (x0, y0) = (b[0].floor(), b[1].floor());
        let (w, h) = (b[2].ceil() - x0, b[3].ceil() - y0);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let most = warp.map_or(1.0, |wp| magnification(wp, b));
        let larger = if most < 1.1 { 1.0 } else { (most * 4.0).ceil() / 4.0 };
        let scale = larger.min(MAX_LAYER_SIDE / w.max(h)).max(0.05);
        Some(Place { origin: (x0, y0), scale, size: ((w * scale).ceil() as u32, (h * scale).ceil() as u32) })
    }

    /// The transform that draws what `world` draws into the picture.
    pub fn draw_into(&self, world: Transform) -> Transform {
        Transform::from_scale(self.scale, self.scale).pre_translate(-self.origin.0, -self.origin.1).pre_concat(world)
    }
}

/// The picture a tilted or blurred node is drawn into, with its smaller copies once a tilt needs them.
pub struct Layer {
    pub pix: Pixmap,
    smaller: OnceLock<Vec<Pixmap>>,
}

impl Layer {
    pub fn new(place: &Place) -> Option<Layer> {
        Some(Layer { pix: Pixmap::new(place.size.0, place.size.1)?, smaller: OnceLock::new() })
    }

    /// The bytes the picture and its smaller copies take.
    pub fn bytes(&self) -> usize {
        self.pix.data().len() / 3 * 4
    }

    /// Draws the picture onto `target`, blurred by `blur` pixels of the target and through `warp`, at `op`.
    pub fn finish(&self, place: &Place, target: &mut Pixmap, warp: Option<&Warp>, blur: f32, op: f32) {
        let sigma = blur * place.scale;
        let soft = (sigma >= MIN_BLUR_PX).then(|| blurred(&self.pix, sigma));
        let (pix, step) = soft.as_ref().map_or((&self.pix, 1.0), |(p, step)| (p, *step));
        let back =
            Transform::from_translate(place.origin.0, place.origin.1).pre_scale(step / place.scale, step / place.scale);
        match warp {
            Some(w) => {
                let fresh;
                let smaller = match soft {
                    Some(_) => {
                        fresh = chain(pix);
                        &fresh
                    }
                    None => self.smaller.get_or_init(|| chain(&self.pix)),
                };
                warp_onto(target, &Mips { base: pix, smaller }, &w.then(&Warp::affine(back)), op)
            }
            None => {
                let paint = PixmapPaint {
                    opacity: op.clamp(0.0, 1.0),
                    blend_mode: BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                target.draw_pixmap(0, 0, pix.as_ref(), &paint, back, None);
            }
        }
    }
}

/// A shadow drawn once to be laid on frames: its picture at full opacity and where its top left pixel goes, in
/// whole pixels from the whole part of its node's translation.
pub struct Shade {
    pub pix: Pixmap,
    pub at: (i32, i32),
}

/// How finely a shadow follows its node between pixels, so a node that moves reuses a few of its shadow's pictures.
const SHADE_STEPS: f32 = 4.0;

/// The whole and the part of a node's translation its shadow is drawn at, in pixels and in `SHADE_STEPS`.
pub fn shade_place(world: Transform) -> ((i32, i32), (i32, i32)) {
    let split = |v: f32| {
        let whole = v.floor();
        (whole as i32, ((v - whole) * SHADE_STEPS).round() as i32)
    };
    let ((x, fx), (y, fy)) = (split(world.tx), split(world.ty));
    ((x, y), (fx, fy))
}

/// The shadow of `path` filled with transform `world`, drawn at the part `fraction` of a pixel its translation has.
pub fn shade(path: &Path, world: Transform, fraction: (i32, i32), d: &Drop) -> Option<Shade> {
    let world = Transform { tx: fraction.0 as f32 / SHADE_STEPS, ty: fraction.1 as f32 / SHADE_STEPS, ..world };
    let k = scale_of(world);
    let sigma = d.blur * k / 2.0;
    let (dx, dy) = (d.x * k, d.y * k);
    let b = path.bounds();
    let mut pts = [
        Point::from_xy(b.left(), b.top()),
        Point::from_xy(b.right(), b.top()),
        Point::from_xy(b.left(), b.bottom()),
        Point::from_xy(b.right(), b.bottom()),
    ];
    world.map_points(&mut pts);
    let r = sigma * 3.0 + 1.0;
    let x0 = (pts.iter().map(|p| p.x).fold(f32::MAX, f32::min) + dx - r).floor();
    let y0 = (pts.iter().map(|p| p.y).fold(f32::MAX, f32::min) + dy - r).floor();
    let x1 = (pts.iter().map(|p| p.x).fold(f32::MIN, f32::max) + dx + r).ceil();
    let y1 = (pts.iter().map(|p| p.y).fold(f32::MIN, f32::max) + dy + r).ceil();
    if x1 <= x0 || y1 <= y0 || (x1 - x0).max(y1 - y0) > MAX_LAYER_SIDE {
        return None;
    }
    let step = step_for(sigma);
    let mut small = Pixmap::new(((x1 - x0) / step).ceil() as u32, ((y1 - y0) / step).ceil() as u32)?;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(Color::from_rgba(d.color[0], d.color[1], d.color[2], d.color[3].min(1.0)).unwrap_or(Color::BLACK));
    let into = Transform::from_scale(1.0 / step, 1.0 / step).pre_translate(dx - x0, dy - y0).pre_concat(world);
    small.fill_path(path, &paint, FillRule::Winding, into, None);
    blur_in_place(&mut small, sigma / step);
    let mut pix = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
    let paint = PixmapPaint { opacity: 1.0, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Bilinear };
    pix.draw_pixmap(0, 0, small.as_ref(), &paint, Transform::from_scale(step, step), None);
    Some(Shade { pix, at: (x0 as i32, y0 as i32) })
}

impl Shade {
    /// Lays the shadow on `target` at `op` for a node whose translation has the whole part `whole`.
    pub fn lay(&self, target: &mut Pixmap, whole: (i32, i32), op: f32) {
        let paint = PixmapPaint {
            opacity: op.clamp(0.0, 1.0),
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        target.draw_pixmap(
            whole.0 + self.at.0,
            whole.1 + self.at.1,
            self.pix.as_ref(),
            &paint,
            Transform::identity(),
            None,
        );
    }
}

/// The outline of what the node fills at `t`, which its shadow follows.
pub fn outline(n: &LNode, t: f64) -> Option<Path> {
    let filled = |s: &super::layout::ShapeData| s.fill.is_some_and(|f| f[3] > 0.0);
    match &n.content {
        Content::Shape(s) if filled(s) => super::draw::to_path(&s.path),
        Content::Image(image) => super::draw::to_path(&super::layout::rounded_rect(n.w, n.h, image.radius)),
        Content::Container { .. } => {
            super::grow::background(n, t).filter(|bg| filled(bg)).and_then(|bg| super::draw::to_path(&bg.path))
        }
        _ => None,
    }
}

/// How much smaller a picture is blurred at: a power of two that leaves the blur at least a pixel there.
fn step_for(sigma: f32) -> f32 {
    let mut step = 1.0;
    while step < 16.0 && sigma / (step * 2.0) >= 1.0 {
        step *= 2.0;
    }
    step
}

/// The picture blurred by `sigma` of its pixels, drawn smaller by the step it returns when the blur is large.
fn blurred(pix: &Pixmap, sigma: f32) -> (Pixmap, f32) {
    let step = step_for(sigma);
    let mut small = if step > 1.0 { shrink(pix, step as usize) } else { pix.clone() };
    blur_in_place(&mut small, sigma / step);
    (small, step)
}

/// The picture `n` times smaller on each side, each pixel the mean of the ones it covers.
fn shrink(pix: &Pixmap, n: usize) -> Pixmap {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let (sw, sh) = (w.div_ceil(n), h.div_ceil(n));
    let src = pix.data();
    let mut out = vec![0u8; sw * sh * 4];
    let mut acc = vec![0u32; sw * 4];
    for sy in 0..sh {
        acc.fill(0);
        for y in sy * n..((sy + 1) * n).min(h) {
            let row = &src[y * w * 4..(y + 1) * w * 4];
            for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
                let a = &mut acc[(x / n) * 4..(x / n) * 4 + 4];
                for k in 0..4 {
                    a[k] += px[k] as u32;
                }
            }
        }
        let count = (n * n) as u32;
        for (o, a) in out[sy * sw * 4..(sy + 1) * sw * 4].iter_mut().zip(&acc) {
            *o = ((a + count / 2) / count) as u8;
        }
    }
    Pixmap::from_vec(out, IntSize::from_wh(sw as u32, sh as u32).expect("non-zero size")).expect("sized to fit")
}

/// Blurs a premultiplied picture by `sigma` pixels in place, close to a Gaussian: three box blurs each way whose
/// width follows `sigma` smoothly, so an animated blur does not step.
fn blur_in_place(pix: &mut Pixmap, sigma: f32) {
    if sigma < MIN_BLUR_PX {
        return;
    }
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let r = ((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0;
    let (whole, part) = (r.floor() as usize, r.fract());
    let mut buf: Vec<f32> = pix.data().iter().map(|v| *v as f32).collect();
    let mut line = vec![0f32; w.max(h) * 4];
    let mut out = vec![0f32; w.max(h) * 4];
    for _ in 0..3 {
        for y in 0..h {
            let row = &mut buf[y * w * 4..(y + 1) * w * 4];
            line[..w * 4].copy_from_slice(row);
            box_line(&line[..w * 4], &mut out[..w * 4], w, whole, part);
            row.copy_from_slice(&out[..w * 4]);
        }
        for x in 0..w {
            for y in 0..h {
                line[y * 4..y * 4 + 4].copy_from_slice(&buf[(y * w + x) * 4..(y * w + x) * 4 + 4]);
            }
            box_line(&line[..h * 4], &mut out[..h * 4], h, whole, part);
            for y in 0..h {
                buf[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&out[y * 4..y * 4 + 4]);
            }
        }
    }
    for (d, v) in pix.data_mut().iter_mut().zip(&buf) {
        *d = v.round().clamp(0.0, 255.0) as u8;
    }
    for px in pix.data_mut().as_chunks_mut::<4>().0 {
        let a = px[3];
        for c in &mut px[..3] {
            *c = (*c).min(a);
        }
    }
}

/// One box blur of `n` pixels of `src`: radius `whole` and `part` of a pixel more on each side, clear past its ends.
fn box_line(src: &[f32], out: &mut [f32], n: usize, whole: usize, part: f32) {
    let at = |i: isize| -> [f32; 4] {
        match usize::try_from(i) {
            Ok(i) if i < n => [src[i * 4], src[i * 4 + 1], src[i * 4 + 2], src[i * 4 + 3]],
            _ => [0.0; 4],
        }
    };
    let norm = 1.0 / (2.0 * whole as f32 + 1.0 + 2.0 * part);
    let r = whole as isize;
    let mut acc = [0f32; 4];
    for i in -r..=r {
        let v = at(i);
        for k in 0..4 {
            acc[k] += v[k];
        }
    }
    for x in 0..n as isize {
        let (before, after, leaving) = (at(x - r - 1), at(x + r + 1), at(x - r));
        for k in 0..4 {
            out[x as usize * 4 + k] = (acc[k] + part * (before[k] + after[k])) * norm;
            acc[k] += after[k] - leaving[k];
        }
    }
}

/// The picture and its copies, each half the size of the one before, for sampling it smaller without aliasing.
struct Mips<'a> {
    base: &'a Pixmap,
    smaller: &'a [Pixmap],
}

/// The copies of `base`, each half the size of the one before, down to a pixel or `MAX_MIPS` of them.
fn chain(base: &Pixmap) -> Vec<Pixmap> {
    let mut smaller: Vec<Pixmap> = Vec::new();
    while smaller.len() < MAX_MIPS {
        let last = smaller.last().unwrap_or(base);
        if last.width() <= 1 && last.height() <= 1 {
            break;
        }
        let next = shrink(last, 2);
        smaller.push(next);
    }
    smaller
}

impl Mips<'_> {
    fn levels(&self) -> usize {
        self.smaller.len() + 1
    }

    /// The premultiplied colour of level `level` at `(u, v)` in level 0's pixels, clear outside it.
    fn bilinear(&self, level: usize, u: f32, v: f32) -> [f32; 4] {
        let pix = if level == 0 { self.base } else { &self.smaller[level - 1] };
        let s = 1.0 / (1u32 << level) as f32;
        let (x, y) = (u * s - 0.5, v * s - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (w, h) = (pix.width() as i32, pix.height() as i32);
        let data = pix.data();
        let texel = |xi: i32, yi: i32| -> [f32; 4] {
            if xi < 0 || yi < 0 || xi >= w || yi >= h {
                return [0.0; 4];
            }
            let i = ((yi * w + xi) * 4) as usize;
            [data[i] as f32, data[i + 1] as f32, data[i + 2] as f32, data[i + 3] as f32]
        };
        let (xi, yi) = (x0 as i32, y0 as i32);
        if xi >= 0 && yi >= 0 && xi + 1 < w && yi + 1 < h {
            let i = ((yi * w + xi) * 4) as usize;
            let j = i + (w * 4) as usize;
            return std::array::from_fn(|k| {
                let (a, b) = (data[i + k] as f32, data[i + 4 + k] as f32);
                let (c, d) = (data[j + k] as f32, data[j + 4 + k] as f32);
                let top = a + (b - a) * fx;
                top + (c + (d - c) * fx - top) * fy
            });
        }
        let (a, b, c, d) = (texel(xi, yi), texel(xi + 1, yi), texel(xi, yi + 1), texel(xi + 1, yi + 1));
        std::array::from_fn(|k| {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            top + (bottom - top) * fy
        })
    }
}

/// Target pixels a thread of `warp_onto` draws at least, so a small picture is drawn on one.
const PIXELS_PER_THREAD: usize = 16_384;
/// Pixels along a row that share one choice of copy and samples.
const SPAN: usize = 8;

/// Draws `mips` onto `target` through `warp`, from its pixels to `target`'s, at `op`. Each target pixel samples
/// the copy of the picture as small as the warp shows it across, a few times along the way it is foreshortened. Rows
/// are drawn on several threads.
fn warp_onto(target: &mut Pixmap, mips: &Mips, warp: &Warp, op: f32) {
    let Some(back) = warp.invert() else { return };
    let (tw, th) = (target.width() as f32, target.height() as f32);
    let whole = [0.0, 0.0, mips.base.width() as f32, mips.base.height() as f32];
    let b = warp.map_rect(whole).unwrap_or([0.0, 0.0, tw, th]);
    let (x0, y0) = (b[0].floor().max(0.0) as usize, b[1].floor().max(0.0) as usize);
    let (x1, y1) = (b[2].ceil().min(tw).max(0.0) as usize, b[3].ceil().min(th).max(0.0) as usize);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let stride = target.width() as usize * 4;
    let rows = y1 - y0;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let threads = (rows * (x1 - x0) / PIXELS_PER_THREAD).clamp(1, cores);
    let per = rows.div_ceil(threads);
    let band = &mut target.data_mut()[y0 * stride..y1 * stride];
    let job = Rows { back, mips, whole, op: op.clamp(0.0, 1.0), x0, x1, stride };
    if threads == 1 {
        job.draw(band, y0);
        return;
    }
    std::thread::scope(|scope| {
        for (i, chunk) in band.chunks_mut(per * stride).enumerate() {
            let job = &job;
            scope.spawn(move || job.draw(chunk, y0 + i * per));
        }
    });
}

/// What `warp_onto` draws each row with.
struct Rows<'a> {
    back: Warp,
    mips: &'a Mips<'a>,
    whole: [f32; 4],
    op: f32,
    x0: usize,
    x1: usize,
    stride: usize,
}

impl Rows<'_> {
    /// Draws the rows of `band`, the first of them row `first` of the target.
    fn draw(&self, band: &mut [u8], first: usize) {
        let m = &self.back.0;
        let levels = self.mips.levels();
        for (r, row) in band.chunks_mut(self.stride).enumerate() {
            let (x, y) = (self.x0 as f32 + 0.5, (first + r) as f32 + 0.5);
            let (mut nu, mut nv, mut nw) =
                (m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5], m[6] * x + m[7] * y + m[8]);
            let mut pick = (1usize, 0usize, 0.0f32, 0.0f32, 0.0f32);
            for (k, px) in (self.x0..self.x1).enumerate() {
                if k > 0 {
                    (nu, nv, nw) = (nu + m[0], nv + m[3], nw + m[6]);
                }
                if nw <= 1e-6 {
                    continue;
                }
                let inv = 1.0 / nw;
                let (u, v) = (nu * inv, nv * inv);
                if u < -2.0 || v < -2.0 || u > self.whole[2] + 2.0 || v > self.whole[3] + 2.0 {
                    continue;
                }
                if k % SPAN == 0 {
                    let j = [
                        (m[0] - m[6] * u) * inv,
                        (m[3] - m[6] * v) * inv,
                        (m[1] - m[7] * u) * inv,
                        (m[4] - m[7] * v) * inv,
                    ];
                    let (lx, ly) = (j[0].hypot(j[1]), j[2].hypot(j[3]));
                    let (major, minor, du, dv) = if lx >= ly { (lx, ly, j[0], j[1]) } else { (ly, lx, j[2], j[3]) };
                    let taps = (major / minor.max(1.0)).ceil().clamp(1.0, MAX_TAPS as f32) as usize;
                    let lod = minor.max(major / MAX_TAPS as f32).max(1.0).log2();
                    let l0 = (lod as usize).min(levels - 1);
                    let blend = if l0 + 1 < levels { lod.fract() } else { 0.0 };
                    pick = (taps, l0, if blend > 0.02 { blend } else { 0.0 }, du, dv);
                }
                let (taps, l0, blend, du, dv) = pick;
                let mut c = [0f32; 4];
                for t in 0..taps {
                    let s = if taps == 1 { 0.0 } else { (t as f32 + 0.5) / taps as f32 - 0.5 };
                    let (su, sv) = (u + s * du, v + s * dv);
                    let a = self.mips.bilinear(l0, su, sv);
                    if blend > 0.0 {
                        let b = self.mips.bilinear(l0 + 1, su, sv);
                        for i in 0..4 {
                            c[i] += a[i] + (b[i] - a[i]) * blend;
                        }
                    } else {
                        for i in 0..4 {
                            c[i] += a[i];
                        }
                    }
                }
                let f = self.op / taps as f32;
                let alpha = c[3] * f;
                if alpha < 0.5 {
                    continue;
                }
                let i = px * 4;
                let keep = 1.0 - alpha / 255.0;
                for k in 0..4 {
                    row[i + k] = (c[k] * f + row[i + k] as f32 * keep).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}
