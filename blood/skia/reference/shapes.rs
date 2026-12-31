//! Draws the random shapes of `shapes_tests.blood` with tiny-skia 0.12 and prints a digest of the outlines and one of the
//! pixels for each: `shapes FROM TO`, with a third argument `any` for coordinates of any size, `painted` for the random
//! paintings of `painted_tests.blood`, which have one digest, or `painted-any`. It needs only the crates `tiny-skia` and
//! `tiny-skia-path`, built in release mode, in which their numbers may overflow.
//!
//! About 2 of 1,000 drawings differ from Blood's on a Mac: its `acos` and `cos` are often off by the last bit, which
//! moves the cut of a cubic curve at the edge of the picture. Built with the feature `no-std-float` and a `libm` that
//! calls Blood's functions, tiny-skia gives the same bytes for all of them.

use tiny_skia::*;
use tiny_skia_path::PathStroker;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn pick(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn num(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.pick(1000001) as f32 / 1000000.0)
    }
}

struct Digest(u64);
impl Digest {
    fn new() -> Self {
        Digest(0xcbf29ce484222325)
    }
    fn byte(&mut self, b: u8) {
        self.0 = (self.0 ^ b as u64).wrapping_mul(0x100000001b3)
    }
    fn bytes(&mut self, b: &[u8]) {
        for x in b {
            self.byte(*x)
        }
    }
    fn float(&mut self, x: f32) {
        self.bytes(&(x + 0.0).to_bits().to_le_bytes())
    }
    fn rect(&mut self, r: Rect) {
        for x in [r.left(), r.top(), r.right(), r.bottom()] {
            self.float(x)
        }
    }
    fn path(&mut self, p: &Path) {
        for v in p.verbs() {
            self.byte(*v as u8)
        }
        for q in p.points() {
            self.float(q.x);
            self.float(q.y)
        }
        self.rect(p.bounds());
    }
}

fn coord(r: &mut Rng, mode: u64) -> f32 {
    match mode {
        0 => r.num(5.0, 95.0),
        1 => r.num(-60.0, 160.0),
        2 => r.num(-3000.0, 3000.0),
        3 => r.pick(50) as f32 * 2.5 - 10.0,
        4 => r.num(49.0, 51.0),
        5 => r.num(-9000000.0, 9000000.0),
        7 => {
            let mut x = r.num(-1.0, 1.0);
            for _ in 0..r.pick(39) {
                x *= 10.0
            }
            if r.pick(4) == 0 {
                1.0 / x
            } else {
                x
            }
        }
        _ => r.num(-100.0, 9000.0),
    }
}

fn point(r: &mut Rng, mode: u64, seen: &mut Vec<(f32, f32)>) -> (f32, f32) {
    let k = r.pick(12);
    let p = if k == 0 && !seen.is_empty() {
        seen[r.pick(seen.len() as u64) as usize]
    } else if k == 1 && seen.len() > 1 {
        let (a, b, t) = (seen[seen.len() - 1], seen[seen.len() - 2], r.num(-1.0, 2.0));
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    } else if k == 2 && !seen.is_empty() {
        (seen[seen.len() - 1].0, coord(r, mode))
    } else {
        let x = coord(r, mode);
        (x, coord(r, mode))
    };
    seen.push(p);
    p
}

fn shape(r: &mut Rng, extreme: bool) -> Option<Path> {
    let mode = r.pick(if extreme { 8 } else { 7 });
    let mut pb = PathBuilder::new();
    let mut seen = Vec::new();
    if r.pick(20) == 0 {
        let (a, b) = (point(r, mode, &mut seen), point(r, mode, &mut seen));
        return match r.pick(3) {
            0 => PathBuilder::from_circle(a.0, a.1, b.0),
            1 => {
                Rect::from_ltrb(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)).and_then(PathBuilder::from_oval)
            }
            _ => Rect::from_ltrb(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)).map(PathBuilder::from_rect),
        };
    }
    let only = r.pick(8);
    let a = point(r, mode, &mut seen);
    pb.move_to(a.0, a.1);
    for _ in 0..1 + r.pick(9) {
        let k = if only < 3 { only } else { r.pick(11) };
        if k == 0 || k == 3 || k == 4 {
            let a = point(r, mode, &mut seen);
            pb.line_to(a.0, a.1)
        } else if k == 1 || k == 5 || k == 6 {
            let (a, b) = (point(r, mode, &mut seen), point(r, mode, &mut seen));
            pb.quad_to(a.0, a.1, b.0, b.1)
        } else if k == 9 {
            pb.close()
        } else if k == 10 {
            let a = point(r, mode, &mut seen);
            pb.move_to(a.0, a.1)
        } else {
            let (a, b, c) = (point(r, mode, &mut seen), point(r, mode, &mut seen), point(r, mode, &mut seen));
            pb.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1)
        }
    }
    if r.pick(2) == 0 {
        pb.close()
    }
    pb.finish()
}

fn transform(r: &mut Rng) -> Transform {
    match r.pick(10) {
        0 => Transform::from_translate(r.num(-30.0, 30.0), r.num(-30.0, 30.0)),
        1 => Transform::from_scale(r.num(0.1, 3.0), r.num(-3.0, 3.0)),
        2 => Transform::from_rotate_at(r.num(-360.0, 360.0), 50.0, 50.0),
        3 => {
            let (a, b, c) = (r.num(-2.0, 2.0), r.num(-2.0, 2.0), r.num(-2.0, 2.0));
            let (d, e, f) = (r.num(-2.0, 2.0), r.num(-50.0, 50.0), r.num(-50.0, 50.0));
            Transform::from_row(a, b, c, d, e, f)
        }
        4 => {
            let t = Transform::from_translate(r.num(0.0, 50.0), 7.0).pre_scale(r.num(0.5, 2.0), r.num(0.5, 2.0));
            t.pre_rotate(r.num(0.0, 90.0)).post_translate(r.num(-9.0, 9.0), 3.0)
        }
        _ => Transform::identity(),
    }
}

fn color(r: &mut Rng) -> Color {
    let (a, b, c) = (r.pick(256) as u8, r.pick(256) as u8, r.pick(256) as u8);
    let d = if r.pick(3) == 0 { 255 } else { r.pick(256) as u8 };
    Color::from_rgba8(a, b, c, d)
}

fn rule(r: &mut Rng) -> FillRule {
    if r.pick(2) == 0 {
        FillRule::Winding
    } else {
        FillRule::EvenOdd
    }
}

fn one(seed: u64, extreme: bool) -> String {
    let mut r = Rng(seed.wrapping_mul(0xD1342543DE82EF95));
    let r = &mut r;
    let mut lines = Digest::new();
    let mut pixels = Digest::new();
    let (mut w, mut h) = (1 + r.pick(130) as u32, 1 + r.pick(130) as u32);
    let wide = r.pick(400);
    if wide == 0 {
        w += 8150
    }
    if wide == 1 {
        h += 8150
    }
    let mut pix = Pixmap::new(w, h).unwrap();
    if r.pick(3) != 0 {
        let c = color(r);
        pix.fill(c)
    }
    let mask = if r.pick(3) == 0 {
        let mut m = Mask::new(w, h).unwrap();
        for _ in 0..1 + r.pick(2) {
            let (p, f, aa, t) = (shape(r, extreme), rule(r), r.pick(2) == 0, transform(r));
            if let Some(p) = p {
                m.fill_path(&p, f, aa, t)
            }
        }
        let k = r.pick(6);
        if k == 0 {
            m.invert()
        }
        if k == 1 {
            let (p, f, t) = (shape(r, extreme), rule(r), transform(r));
            if let Some(p) = p {
                m.intersect_path(&p, f, true, t)
            }
        }
        pixels.bytes(m.data());
        Some(m)
    } else {
        None
    };
    for _ in 0..1 + r.pick(3) {
        let kind = r.pick(6);
        let t = transform(r);
        let mut paint = Paint::default();
        paint.set_color(color(r));
        paint.anti_alias = r.pick(3) != 0;
        let f = rule(r);
        if kind == 0 {
            let (x, y, a, b) = (coord(r, 1), coord(r, 1), r.num(0.0, 150.0), r.num(0.0, 150.0));
            let k = r.pick(3);
            let rect = if k == 0 {
                Rect::from_xywh(x.floor(), y.floor(), a.floor(), b.floor())
            } else if k == 1 {
                Rect::from_xywh(x, y, a * 0.01, b)
            } else {
                Rect::from_xywh(x, y, a, b)
            };
            if let Some(rect) = rect {
                pix.fill_rect(rect, &paint, t, mask.as_ref())
            }
            continue;
        }
        let p = shape(r, extreme);
        let width = if r.pick(3) == 0 { r.num(0.0, 1.0) } else { r.num(0.0, 40.0) };
        let miter = r.num(0.5, 10.0);
        let cap = match r.pick(3) {
            0 => LineCap::Butt,
            1 => LineCap::Round,
            _ => LineCap::Square,
        };
        let join = match r.pick(4) {
            0 => LineJoin::Miter,
            1 => LineJoin::MiterClip,
            2 => LineJoin::Round,
            _ => LineJoin::Bevel,
        };
        let mut dash = Vec::new();
        for _ in 0..2 * (1 + r.pick(2)) {
            dash.push(if r.pick(8) == 0 { 0.0 } else { r.num(0.0, 30.0) })
        }
        let offset = r.num(-60.0, 60.0);
        let Some(mut p) = p else {
            lines.byte(9);
            continue;
        };
        lines.path(&p);
        match p.compute_tight_bounds() {
            Some(b) => lines.rect(b),
            None => lines.byte(8),
        }
        let scale = PathStroker::compute_resolution_scale(&t);
        if kind >= 4 {
            let Some(d) = StrokeDash::new(dash, offset) else {
                lines.byte(7);
                continue;
            };
            if p.bounds().width() + p.bounds().height() > 40000.0 {
                continue;
            }
            let Some(q) = p.dash(&d, scale) else {
                lines.byte(6);
                continue;
            };
            p = q;
            lines.path(&p);
        }
        if kind >= 3 {
            let stroke = Stroke { width, miter_limit: miter, line_cap: cap, line_join: join, dash: None };
            let Some(q) = p.stroke(&stroke, scale) else {
                lines.byte(5);
                continue;
            };
            p = q;
            lines.path(&p);
        }
        pix.fill_path(&p, &paint, if kind >= 3 { FillRule::Winding } else { f }, t, mask.as_ref());
    }
    if r.pick(8) == 0 {
        if let Some(m) = &mask {
            pix.apply_mask(m)
        }
    }
    if r.pick(8) == 0 {
        for k in [MaskType::Alpha, MaskType::Luminance] {
            pixels.bytes(Mask::from_pixmap(pix.as_ref(), k).data())
        }
    }
    pixels.bytes(pix.data());
    if let Some(i) = transform(r).invert() {
        for x in [i.sx, i.kx, i.ky, i.sy, i.tx, i.ty] {
            lines.float(x)
        }
    }
    format!("{:016x} {:016x}", lines.0, pixels.0)
}

fn picture(r: &mut Rng, w: u32, h: u32, extreme: bool) -> Pixmap {
    let mut pix = Pixmap::new(w, h).unwrap();
    let k = r.pick(8);
    if k == 0 {
        for x in pix.data_mut() {
            *x = r.pick(256) as u8
        }
        return pix;
    }
    if k < 6 {
        let c = color(r);
        pix.fill(c)
    }
    for _ in 0..r.pick(3) {
        let (p, f, t) = (shape(r, extreme), rule(r), transform(r));
        let mut paint = Paint::default();
        paint.set_color(color(r));
        if let Some(p) = p {
            pix.fill_path(&p, &paint, f, t, None)
        }
    }
    pix
}

fn quality(r: &mut Rng) -> FilterQuality {
    match r.pick(3) {
        0 => FilterQuality::Nearest,
        1 => FilterQuality::Bilinear,
        _ => FilterQuality::Bicubic,
    }
}

fn blend(r: &mut Rng) -> BlendMode {
    match r.pick(10) {
        0 => BlendMode::Clear,
        1 => BlendMode::Source,
        2 | 3 => BlendMode::Multiply,
        4 | 5 => BlendMode::Screen,
        _ => BlendMode::SourceOver,
    }
}

fn placed(r: &mut Rng) -> Transform {
    match r.pick(4) {
        0 => {
            let (x, y) = (r.pick(60) as f32 - 20.0, r.pick(60) as f32 - 20.0);
            Transform::from_translate(x, y)
        }
        1 => {
            let k = r.num(0.05, 1.2);
            Transform::from_scale(k, k)
        }
        _ => transform(r),
    }
}

fn opacity(r: &mut Rng) -> f32 {
    if r.pick(2) == 0 {
        1.0
    } else {
        r.num(-0.1, 1.1)
    }
}

fn painting(seed: u64, extreme: bool) -> String {
    let mut r = Rng(seed.wrapping_mul(0xD1342543DE82EF95) ^ 0x5851F42D4C957F2D);
    let r = &mut r;
    let mut pixels = Digest::new();
    let most = if r.pick(6) == 0 { 4 } else { 130 };
    let (mut w, mut h) = (1 + r.pick(most) as u32, 1 + r.pick(most) as u32);
    let wide = r.pick(400);
    if wide == 0 {
        w += 8150
    }
    if wide == 1 {
        h += 8150
    }
    let mut pix = picture(r, w, h, extreme);
    let (a, b) = (1 + r.pick(60) as u32, 1 + r.pick(60) as u32);
    let source = picture(r, a, b, extreme);
    let mask = if r.pick(3) == 0 {
        let mut m = Mask::new(w, h).unwrap();
        for _ in 0..1 + r.pick(2) {
            let (p, f, aa, t) = (shape(r, extreme), rule(r), r.pick(2) == 0, transform(r));
            if let Some(p) = p {
                m.fill_path(&p, f, aa, t)
            }
        }
        if r.pick(4) == 0 {
            m.invert()
        }
        Some(m)
    } else {
        None
    };
    for _ in 0..1 + r.pick(4) {
        let kind = r.pick(8);
        let t = placed(r);
        let mode = blend(r);
        if kind < 2 {
            let (x, y) = (r.pick(140) as i32 - 40, r.pick(140) as i32 - 40);
            let (opacity, quality) = (opacity(r), quality(r));
            let paint = PixmapPaint { opacity, blend_mode: mode, quality };
            pix.draw_pixmap(x, y, source.as_ref(), &paint, t, mask.as_ref());
            pixels.bytes(pix.data());
            continue;
        }
        let mut paint = Paint::default();
        paint.set_color(color(r));
        paint.blend_mode = mode;
        paint.anti_alias = r.pick(4) != 0;
        paint.force_hq_pipeline = r.pick(4) == 0;
        if r.pick(2) == 0 {
            let spread = match r.pick(3) {
                0 => SpreadMode::Pad,
                1 => SpreadMode::Reflect,
                _ => SpreadMode::Repeat,
            };
            let (quality, opacity, place) = (quality(r), opacity(r), placed(r));
            paint.shader = Pattern::new(source.as_ref(), spread, quality, opacity, place);
        }
        if kind == 2 {
            let (x, y, a, b) = (coord(r, 1), coord(r, 1), r.num(0.0, 150.0), r.num(0.0, 150.0));
            if let Some(rect) = Rect::from_xywh(x, y, a, b) {
                pix.fill_rect(rect, &paint, t, mask.as_ref())
            }
        } else if kind == 3 {
            let (p, f) = (shape(r, extreme), rule(r));
            if let Some(p) = p {
                pix.fill_path(&p, &paint, f, t, mask.as_ref())
            }
        } else {
            let p = shape(r, extreme);
            let width = match r.pick(6) {
                0 => 0.0,
                1 => r.num(-0.1, 20.0),
                _ => r.num(0.0, 1.0),
            };
            let line_cap = match r.pick(3) {
                0 => LineCap::Butt,
                1 => LineCap::Round,
                _ => LineCap::Square,
            };
            let dashed = r.pick(4) == 0;
            let (on, off, offset) = (r.num(0.0, 30.0), r.num(0.0, 30.0), r.num(-60.0, 60.0));
            if let Some(p) = p {
                let small = p.bounds().width() + p.bounds().height() <= 40000.0;
                let dash = if dashed && small { StrokeDash::new(vec![on, off], offset) } else { None };
                let stroke = Stroke { width, line_cap, dash, ..Default::default() };
                pix.stroke_path(&p, &paint, &stroke, t, mask.as_ref())
            }
        }
        pixels.bytes(pix.data());
    }
    format!("{:016x}", pixels.0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (from, to): (u64, u64) = (args[0].parse().unwrap(), args[1].parse().unwrap());
    let kind = args.get(2).map_or("", String::as_str);
    std::panic::set_hook(Box::new(|_| {}));
    for seed in from..to {
        let line = std::panic::catch_unwind(|| match kind {
            "painted" => painting(seed, false),
            "painted-any" => painting(seed, true),
            _ => one(seed, kind == "any"),
        });
        println!("{seed} {}", line.unwrap_or("panic".into()));
    }
}
