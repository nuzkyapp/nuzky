//! What makes a drawn shape look made rather than filled: a block of colour behind it, as thick lettering has, and the
//! dots or grain of a printed surface.

use std::sync::LazyLock;

use kurbo::{BezPath, Shape as _};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, IntSize, LineJoin, Mask, Paint, Path, Pattern, Pixmap, Rect, SpreadMode,
    Stroke, Transform,
};

/// The most a block may be deep, in u.
pub const MAX_BLOCK: f32 = 120.0;
/// Down and to the right by as much, the way the light falls on every graphic.
const LEAN: (f32, f32) = (0.78, 0.62);

/// A solid side as deep as `depth` u behind a shape or a text, in one colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub depth: f32,
    pub color: [f32; 4],
}

impl Block {
    /// How far from its place the side reaches when `depth` of it shows, in u.
    pub fn lean(depth: f32) -> (f32, f32) {
        (depth * LEAN.0, depth * LEAN.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Halftone dots that grow towards the bottom right.
    Dots,
    /// The fine grain of paper.
    Grain,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Print {
    pub kind: Kind,
    pub color: [f32; 4],
    /// Between the middles of two dots, in u.
    pub step: f32,
}

/// Lays `path`, with its stroke when it has one, again and again from the far end of its block to its place.
pub fn draw_block(path: &Path, stroke: f32, b: &Block, world: Transform, op: f32, target: &mut Pixmap) {
    let scale = (world.sx * world.sy - world.kx * world.ky).abs().sqrt();
    let steps = (b.depth * scale).ceil().clamp(1.0, 160.0) as usize;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(rgba(b.color, op));
    for i in (1..=steps).rev() {
        let (x, y) = Block::lean(b.depth * i as f32 / steps as f32);
        let at = world.pre_translate(x, y);
        target.fill_path(path, &paint, FillRule::Winding, at, None);
        if stroke > 0.0 {
            let stroke = Stroke { width: stroke, line_join: LineJoin::Round, ..Default::default() };
            target.stroke_path(path, &paint, &stroke, at, None);
        }
    }
}

/// A pale edge `width` u around `path` and its stroke, with a soft line of shadow under it.
pub fn draw_rim(path: &Path, width: f32, stroke: f32, world: Transform, op: f32, target: &mut Pixmap) {
    for (color, by, down) in
        [([0.0, 0.0, 0.0, 0.10], 5.0, 7.0), ([0.0, 0.0, 0.0, 0.16], 2.0, 4.0), ([1.0, 0.99, 0.965, 1.0], 0.0, 0.0)]
    {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(rgba(color, op));
        let stroke = Stroke { width: stroke + 2.0 * width + by, line_join: LineJoin::Round, ..Default::default() };
        let at = world.pre_translate(down * 0.5, down);
        target.stroke_path(path, &paint, &stroke, at, None);
        target.fill_path(path, &paint, FillRule::Winding, at, None);
    }
}

fn rgba(c: [f32; 4], op: f32) -> Color {
    Color::from_rgba(c[0], c[1], c[2], (c[3] * op).clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
}

/// The dots of a print over the box `b`, small at its top left and touching at its bottom right.
pub fn dots(b: kurbo::Rect, step: f32) -> BezPath {
    const MOST: f64 = 4000.0;
    let area = b.width() * b.height();
    let step = (step as f64).max(4.0).max((area / MOST).sqrt());
    let mut out = BezPath::new();
    let rows = (b.height() / (step / 2.0)).ceil() as usize;
    let columns = (b.width() / step).ceil() as usize + 1;
    for r in 0..=rows {
        for c in 0..=columns {
            let x = b.x0 + (c as f64 + if r % 2 == 0 { 0.0 } else { 0.5 }) * step;
            let y = b.y0 + r as f64 * step / 2.0;
            let along =
                ((x - b.x0) / b.width().max(1.0) * 0.45 + (y - b.y0) / b.height().max(1.0) * 0.55).clamp(0.0, 1.0);
            let radius = step * 0.36 * ((along - 0.25) / 0.75).max(0.0).powf(0.8);
            if radius > step * 0.05 {
                out.extend(kurbo::Circle::new((x, y), radius).path_elements(0.1));
            }
        }
    }
    out
}

const GRAIN_SIDE: u32 = 256;

/// Speckles darker and lighter than what they lie on, the same on every computer.
static GRAIN: LazyLock<Pixmap> = LazyLock::new(|| {
    let mut state = 0x9E37_79B9_u32;
    let mut data = Vec::with_capacity((GRAIN_SIDE * GRAIN_SIDE * 4) as usize);
    for _ in 0..GRAIN_SIDE * GRAIN_SIDE {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let v = (state >> 8) as f32 / (u32::MAX >> 8) as f32 * 2.0 - 1.0;
        let alpha = (v.abs().powf(2.2) * 46.0) as u8;
        // Light speckles show more than dark ones, so they are fainter.
        let (tone, alpha) = if v > 0.0 { (alpha / 3, alpha / 3) } else { (0, alpha) };
        data.extend([tone, tone, tone, alpha]);
    }
    let size = IntSize::from_wh(GRAIN_SIDE, GRAIN_SIDE).expect("not empty");
    Pixmap::from_vec(data, size).expect("sized to fit")
});

/// Prints on what `path` fills: `dots` laid out before, or grain.
pub fn draw_print(path: &Path, p: &Print, dots: Option<&Path>, world: Transform, op: f32, target: &mut Pixmap) {
    match (p.kind, dots) {
        (Kind::Grain, _) => {
            let shader = Pattern::new(
                GRAIN.as_ref(),
                SpreadMode::Repeat,
                FilterQuality::Bilinear,
                op.clamp(0.0, 1.0),
                Transform::from_scale(1.4, 1.4),
            );
            let paint = Paint { shader, anti_alias: true, blend_mode: BlendMode::SourceOver, ..Default::default() };
            target.fill_path(path, &paint, FillRule::Winding, world, None);
        }
        (Kind::Dots, Some(dots)) => {
            let Some(b) = path.bounds().transform(world) else { return };
            let whole = Rect::from_ltrb(0.0, 0.0, target.width() as f32, target.height() as f32);
            let Some(b) = whole.and_then(|w| w.intersect(&b)).and_then(|b| b.round_out()) else { return };
            let (Some(mut layer), Some(mut mask)) =
                (Pixmap::new(b.width(), b.height()), Mask::new(b.width(), b.height()))
            else {
                return;
            };
            let at = Transform::from_translate(-b.x() as f32, -b.y() as f32).pre_concat(world);
            let mut paint = Paint { anti_alias: true, ..Default::default() };
            paint.set_color(rgba(p.color, op));
            layer.fill_path(dots, &paint, FillRule::Winding, at, None);
            mask.fill_path(path, FillRule::Winding, true, at);
            layer.apply_mask(&mask);
            target.draw_pixmap(b.x(), b.y(), layer.as_ref(), &Default::default(), Transform::identity(), None);
        }
        (Kind::Dots, None) => {}
    }
}

/// `path` and `more` as one outline.
pub fn joined(path: &BezPath, more: Option<&BezPath>) -> BezPath {
    let mut out = path.clone();
    out.extend(more.into_iter().flat_map(|m| m.elements().iter().copied()));
    out
}

/// `c` as its shaded side: darker, a little richer.
pub fn shaded(c: [f32; 4], by: f32) -> [f32; 4] {
    let mean = (c[0] + c[1] + c[2]) / 3.0;
    let side = |v: f32| ((v + (v - mean) * 0.15) * (1.0 - by)).clamp(0.0, 1.0);
    [side(c[0]), side(c[1]), side(c[2]), c[3]]
}

pub fn path_of(p: &BezPath) -> Option<Path> {
    super::draw::to_path(p).filter(|p| p.bounds().width() > 0.0 || p.bounds().height() > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: f32) -> Path {
        tiny_skia::PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, side, side).unwrap())
    }

    #[test]
    fn a_block_fills_the_way_from_its_far_end_to_the_shape() {
        let mut target = Pixmap::new(60, 60).unwrap();
        let block = Block { depth: 20.0, color: [1.0, 0.0, 0.0, 1.0] };
        draw_block(&square(20.0), 0.0, &block, Transform::identity(), 1.0, &mut target);
        let (x, y) = Block::lean(20.0);
        let filled = |x: f32, y: f32| target.pixel(x as u32, y as u32).unwrap().alpha() == 255;
        assert!(filled(10.0 + x / 2.0, 10.0 + y / 2.0) && filled(18.0 + x - 1.0, 18.0 + y - 1.0));
        assert!(!filled(19.0 + x, 2.0) && !filled(50.0, 50.0));
    }
}
