//! What a graphic does over time that a still does not show, read from its layout and motion without drawing it:
//! findings at the scene's keyframes and every 250 ms, and per node when it moves, how far it overshoots and how fast.

use std::collections::{BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use serde_json::Value;
use tiny_skia::Transform;

use super::anim::Track;
use super::depth::{self, Warp};
use super::draw::{fitted, intersect, local, map_rect, own_box, wipe_rect};
use super::layout::{Content, LNode, Laid, ShapeData};
use super::{Parts, cue_times, grow, laid_in, state};
use crate::model::{Clip, Project};
use crate::text::TextRenderer;

/// Moments a graphic is checked at: its keyframes, then every `GRID` seconds, at most `MAX_MOMENTS` in all.
const GRID: f64 = 0.25;
const MAX_MOMENTS: usize = 64;
/// A move or fade quicker than this reads as a jump.
pub const MIN_MOVE_S: f64 = 0.15;
/// Speeds a move may start or stop at while it shows: u/s, degrees/s and scale/s.
pub const MAX_JUMP_U_S: f64 = 120.0;
const MAX_JUMP_DEG_S: f64 = 60.0;
const MAX_JUMP_SCALE_S: f64 = 0.5;
/// A text blurred this much in u while it stands still does not read.
const MAX_STILL_BLUR: f32 = 1.0;
/// Reading time: this much plus a second for every `READ_CHARS_PER_S` characters, at least `MIN_READ_S`.
const READ_BASE_S: f64 = 0.4;
const READ_CHARS_PER_S: f64 = 17.0;
const MIN_READ_S: f64 = 1.0;
/// A plate may show whole without its content this long, which bisection cannot tell from none.
pub(super) const MAX_EMPTY_S: f64 = 0.1;
/// A plate is largely empty while what has come in fills less than this share of the room its content takes, and may
/// show so for `MAX_SPARSE_S` while its items come in one after another.
const MIN_FILLED: f32 = 2.0 / 3.0;
const MAX_SPARSE_S: f64 = 1.0;
/// How far past an edge counts, in u.
const SLACK: f32 = 1.0;
/// The smallest text a phone shows readably on a vertical video, whatever the role allows elsewhere: 40 of 1080 pixels.
const MIN_PHONE_U: f32 = 32.0;
/// A centred graphic this close beside the captions' middle was meant to be over it: on a vertical video the middle of the
/// safe area is 48 u left of the frame's.
const MAX_NEAR_MISS_U: f32 = 60.0;
/// Motion numbers look at a node this often, at most `MAX_SAMPLES` times over the scene or one move.
const SAMPLES_PER_S: f64 = 240.0;
const MAX_SAMPLES: f64 = 4800.0;

/// Something about the graphic an agent should fix: the node (its id, else its path), when in scene seconds, and what.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Finding {
    pub kind: &'static str,
    pub node: String,
    pub at: f64,
    pub message: String,
}

/// How one node moves: when its first move starts and comes to rest, how far past rest it goes on the way (percent of
/// the move), its peak speeds, and at each asked time how much of its stroke is drawn, how much of it shows and its
/// number.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct NodeMotion {
    pub node: String,
    pub enter: f64,
    pub settle: f64,
    pub overshoot: f64,
    pub peak_speed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_turn: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_tilt: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim: Option<Vec<[f64; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reveal: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Vec<f64>>,
}

/// A text while it shows whole: when (scene seconds and timeline time), where on the canvas in pixels, and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct TextShown {
    pub node: String,
    pub at: f64,
    pub time_us: i64,
    pub rect: [f32; 4],
    pub color: [f32; 4],
}

/// What `inspect_frames` tells about a graphic besides its pictures.
pub struct Inspection {
    pub findings: Vec<Finding>,
    pub motion: Vec<NodeMotion>,
    pub texts: Vec<TextShown>,
    /// The graphic's scene with every text hidden, to see what is behind them.
    pub without_texts: Value,
}

/// A node at one moment: its transform from its box to canvas u, the tilts of it and its containers after that, its
/// opacity (its first word's in a text revealed by word), the part of the canvas it may show in, whether its words have
/// all come in, its size then and how blurred it is in canvas u.
#[derive(Clone, Copy)]
struct Seen {
    world: Transform,
    warp: Option<Warp>,
    opacity: f32,
    region: Option<[f32; 4]>,
    words_done: bool,
    size: (f32, f32),
    blur: f32,
}

impl Seen {
    /// The box around where the rectangle `r` of the node's u shows on the canvas, in u.
    fn rect(&self, r: [f32; 4]) -> [f32; 4] {
        let flat = map_rect(r, self.world);
        self.warp.and_then(|w| w.map_rect(flat)).unwrap_or(flat)
    }
}

fn warp_rect(warp: Option<Warp>, r: [f32; 4]) -> [f32; 4] {
    warp.and_then(|w| w.map_rect(r)).unwrap_or(r)
}

fn isect(a: Option<[f32; 4]>, b: [f32; 4]) -> Option<[f32; 4]> {
    Some(a.map_or(b, |a| intersect(a, b)))
}

fn hull(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The box of everything the node holds that draws, laid out, in the node's u.
fn held(n: &LNode) -> Option<[f32; 4]> {
    n.children
        .iter()
        .filter_map(|c| {
            let b = [draws(c).then(|| own_box(c)), held(c)].into_iter().flatten().reduce(hull)?;
            Some([b[0] + c.x, b[1] + c.y, b[2] + c.x, b[3] + c.y])
        })
        .reduce(hull)
}

fn area(r: [f32; 4]) -> f32 {
    (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0)
}

fn scale_of(tf: Transform) -> f32 {
    (tf.sx * tf.sy - tf.kx * tf.ky).abs().sqrt()
}

fn label(n: &LNode) -> String {
    n.id.clone().unwrap_or_else(|| n.path.clone())
}

fn nodes(n: &LNode) -> Vec<&LNode> {
    let mut out = vec![n];
    for c in &n.children {
        out.extend(nodes(c));
    }
    out
}

fn is_text(n: &LNode) -> bool {
    matches!(n.content, Content::Text { .. } | Content::Number(_))
}

fn is_image(n: &LNode) -> bool {
    matches!(n.content, Content::Image(_))
}

fn is_plate(n: &LNode) -> bool {
    matches!(&n.content, Content::Container { bg: Some(bg), .. } if bg.fill.is_some_and(|f| f[3] > 0.0))
}

fn draws(n: &LNode) -> bool {
    match &n.content {
        Content::Container { bg, .. } => bg.is_some(),
        Content::Pending(_) => false,
        _ => true,
    }
}

/// Whether a container shows its edge: a fill or stroke, or a clip that hides what runs past it.
fn edged(n: &LNode) -> bool {
    matches!(&n.content, Content::Container { bg, clip } if bg.is_some() || *clip)
}

/// Whether something inside the node moves, as a strip through a clipped window does.
fn slides(n: &LNode) -> bool {
    let changes = |tracks: &[Track]| tracks.iter().any(|t| t.keys.windows(2).any(|k| (k[1].1 - k[0].1).abs() > 1e-6));
    n.children.iter().any(|c| changes(&c.motion.x) || changes(&c.motion.y) || slides(c))
}

/// Each text or number laid out past the edge of its container, or of a container around that which shows its edge:
/// the farthest it runs past any of them, where it is laid out, `around` holding its containers and their boxes. A
/// clipped container that something moves through, such as a ticker's window, hides what runs past it on purpose, so
/// neither it nor the containers around it count for what is inside it; `from` is the first of `around` that does.
fn past_edges<'a>(
    n: &'a LNode,
    at: (f32, f32),
    around: &mut Vec<(&'a LNode, [f32; 4])>,
    from: usize,
    found: &mut impl FnMut(&LNode, String),
) {
    let (x, y) = (at.0 + n.x, at.1 + n.y);
    let b = [x, y, x + n.w, y + n.h];
    if is_text(n) {
        let b = rest_box(n, (x, y)).unwrap_or(b);
        let parent = around.len().saturating_sub(1);
        let farthest = around
            .iter()
            .enumerate()
            .filter(|(k, (a, _))| *k >= from && (*k == parent || edged(a)))
            .flat_map(|(k, (a, ab))| {
                [(ab[0] - b[0], "left"), (b[2] - ab[2], "right"), (ab[1] - b[1], "top"), (b[3] - ab[3], "bottom")]
                    .map(|(by, edge)| (by, edge, k, *a))
            })
            .filter(|(by, ..)| *by > SLACK)
            .max_by(|p, q| p.0.total_cmp(&q.0));
        if let Some((by, edge, k, a)) = farthest {
            let of = if k == parent { format!("its {}", a.kind) } else { format!("the {} \"{}\"", a.kind, label(a)) };
            found(n, format!("runs {by:.0} u past the {edge} edge of {of}"));
        }
    }
    around.push((n, b));
    let window = matches!(n.content, Content::Container { clip: true, .. }) && slides(n);
    let from = if window { around.len() } else { from };
    for c in &n.children {
        past_edges(c, (x, y), around, from, found);
    }
    around.pop();
}

/// The node's box laid out at `at`, taken through the tilt it comes to rest at, when it has one.
fn rest_box(n: &LNode, at: (f32, f32)) -> Option<[f32; 4]> {
    let last = |ts: &[Track]| ts.iter().map(Track::last).sum::<f64>() as f32;
    let tilt = (last(&n.motion.tilt_x), last(&n.motion.tilt_y));
    if tilt.0.abs() <= 0.01 && tilt.1.abs() <= 0.01 {
        return None;
    }
    let pivot = Transform::from_translate(at.0 + n.pivot.0, at.1 + n.pivot.1);
    depth::warp(pivot, tilt)?.map_rect([at.0, at.1, at.0 + n.w, at.1 + n.h])
}

/// The text's size in u and its role's smallest.
fn text_size(n: &LNode) -> Option<(f32, f32)> {
    match &n.content {
        Content::Text { tl, min, .. } => Some((tl.size, *min)),
        Content::Number(num) => Some((num.style.size, num.min)),
        _ => None,
    }
}

/// A graphic laid out on its project, with where its clip puts it.
struct Graphic<'a> {
    laid: &'a Laid,
    clip: &'a Clip,
    project: &'a Project,
    scene_start_us: i64,
    max_index: usize,
}

impl Graphic<'_> {
    fn time_us(&self, t: f64) -> i64 {
        self.scene_start_us + (t * 1e6).round() as i64
    }

    /// The clip's transform at scene time `t`, from the scene's canvas u to the canvas in u, and its opacity.
    fn placed(&self, t: f64) -> (Transform, f32) {
        let (tr, _) = crate::effects::transform_at(self.clip, self.time_us(t));
        let a = self.laid.artboard;
        let (cx, cy) = ((a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0);
        let u = self.laid.u_px.max(1e-6);
        let (dx, dy) = (tr.x * self.project.canvas.width as f32 / u, tr.y * self.project.canvas.height as f32 / u);
        let tf = Transform::from_translate(cx + dx, cy + dy)
            .pre_concat(Transform::from_rotate(tr.rotation))
            .pre_scale(tr.scale, tr.scale)
            .pre_translate(-cx, -cy);
        (tf, tr.opacity.clamp(0.0, 1.0))
    }

    fn walk(&self, t: f64) -> Vec<Option<Seen>> {
        let mut out = vec![None; self.max_index + 1];
        let (tf, op) = self.placed(t);
        let base = fitted(tf.pre_translate(self.laid.artboard[0], self.laid.artboard[1]), self.laid);
        let at = (base, None, 0.0);
        walk(&self.laid.root, t, at, op, None, grow::root_shift(&self.laid.root, t), &mut out);
        out
    }
}

/// The transform from a node's container to canvas u, the tilts after it and how blurred the container is.
type Parent = (Transform, Option<Warp>, f32);

fn walk(
    n: &LNode,
    t: f64,
    (parent, warp, blur): Parent,
    op: f32,
    region: Option<[f32; 4]>,
    shift: grow::Shift,
    out: &mut [Option<Seen>],
) {
    let Some((ltf, lop)) = local(n, t, shift) else { return };
    let world = parent.pre_concat(ltf);
    let warp = match (warp, depth::warp_of(n, t, world)) {
        (Some(outer), Some(own)) => Some(outer.then(&own)),
        (outer, own) => outer.or(own),
    };
    let blur = blur.hypot(n.motion.blur(t) * depth::scale_of(world));
    let opacity = op * lop;
    let size = grow::size_at(n, t);
    let mut region = region;
    if let Content::Container { clip: true, .. } = &n.content {
        region = isect(region, warp_rect(warp, map_rect([0.0, 0.0, size.0, size.1], world)));
    }
    if let Some((p, d)) = n.motion.wipe(t) {
        region = isect(region, warp_rect(warp, map_rect(wipe_rect(size, p, d), world)));
    }
    let (words_done, first_word) = match (&n.motion.words, &n.content) {
        (Some(w), Content::Text { tl, .. }) => (t >= w.end(tl.words.len()), w.word(0, t).1),
        _ => (true, 1.0),
    };
    if let Some(slot) = out.get_mut(n.index) {
        *slot = Some(Seen { world, warp, opacity: opacity * first_word, region, words_done, size, blur });
    }
    let shifts = grow::shifts(n, t);
    for (i, c) in n.children.iter().enumerate() {
        walk(c, t, (world, warp, blur), opacity, region, grow::nth(&shifts, i), out);
    }
}

/// The node's box on the canvas in u while `seen`, its stroke included, and the part of it that shows.
fn boxes(n: &LNode, seen: &Seen) -> ([f32; 4], [f32; 4]) {
    let b = match n.grow {
        Some(_) => [0.0, 0.0, seen.size.0, seen.size.1],
        None => own_box(n),
    };
    let pad = match &n.content {
        Content::Shape(shape) => shape.stroke.map_or(0.0, |(_, width)| width / 2.0),
        _ => 0.0,
    };
    let whole = seen.rect([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]);
    let shown = seen.region.map_or(whole, |r| intersect(whole, r));
    (whole, shown)
}

/// `shown`, the part of the node that shows, with where its shadow darkens the picture.
fn shadowed(n: &LNode, seen: &Seen, shown: [f32; 4]) -> [f32; 4] {
    let Some(d) = n.shadow else { return shown };
    let k = depth::scale_of(seen.world);
    let (grow, dx, dy) = (d.blur * 0.5 * k, d.x * k, d.y * k);
    hull(shown, [shown[0] + dx - grow, shown[1] + dy - grow, shown[2] + dx + grow, shown[3] + dy + grow])
}

fn shows(n: &LNode, seen: &Seen, t: f64) -> bool {
    drawn(n, t) && seen.opacity >= 0.05 && area(boxes(n, seen).1) > 0.0
}

/// Whether the renderer draws any of the node at `t`, as `draw_shape` decides: a fill that is not clear, or a stroke
/// that is not clear and whole or trimmed to at least 0.05 u, so a path that draws itself shows nothing before it starts.
fn drawn(n: &LNode, t: f64) -> bool {
    let paints = |shape: &ShapeData, (start, end): (f32, f32)| {
        let whole = start <= 0.0001 && end >= 0.9999;
        let stroked = shape.stroke.is_some_and(|(color, _)| color[3] > 0.0);
        shape.fill.is_some_and(|fill| fill[3] > 0.0) || (stroked && (whole || (end - start) * shape.total >= 0.05))
    };
    match &n.content {
        Content::Shape(shape) => paints(shape, n.motion.trim(t)),
        Content::Container { bg: Some(bg), .. } => paints(bg, (0.0, 1.0)),
        _ => true,
    }
}

/// Every keyframe of the node's own motion, as tracks with what each one changes and how much counts as a change.
fn tracks(n: &LNode) -> Vec<(&'static str, &Track, f64)> {
    let m = &n.motion;
    let mut out = Vec::new();
    for (name, list, min) in [
        ("x", &m.x, 8.0),
        ("y", &m.y, 8.0),
        ("rotation", &m.rotation, 5.0),
        ("scale", &m.scale, 0.1),
        ("scaleX", &m.sx, 0.1),
        ("scaleY", &m.sy, 0.1),
        ("opacity", &m.opacity, 0.5),
        ("tiltX", &m.tilt_x, 5.0),
        ("tiltY", &m.tilt_y, 5.0),
        ("blur", &m.blur, 4.0),
        ("trim", &m.trim, 0.5),
    ] {
        out.extend(list.iter().map(|tr| (name, tr, min)));
    }
    out.extend(m.trim_start.iter().map(|tr| ("trim", tr, 0.5)));
    out.extend(m.wipe.iter().map(|(tr, _)| ("wipe", tr, 0.5)));
    out.extend(m.value.iter().map(|tr| ("value", tr, 0.0)));
    out
}

/// The spans of time the node's own motion changes it, in order.
fn moves(n: &LNode) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = tracks(n)
        .into_iter()
        .flat_map(|(_, tr, _)| tr.keys.windows(2).filter(|w| (w[1].1 - w[0].1).abs() > 1e-9).map(|w| (w[0].0, w[1].0)))
        .collect();
    if let Some(c) = &n.motion.count {
        spans.push((c.at, c.at + c.dur));
    }
    if let (Some(w), Content::Text { tl, .. }) = (&n.motion.words, &n.content) {
        spans.push((w.start, w.end(tl.words.len())));
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans
}

fn moments(laid: &Laid) -> Vec<f64> {
    let end = (laid.duration - 1e-3).max(0.0);
    let mut keys: Vec<f64> = Vec::new();
    for n in nodes(&laid.root) {
        for (a, b) in moves(n) {
            keys.extend([a, b]);
        }
        for (name, tr, _) in tracks(n) {
            if !matches!(name, "x" | "y" | "rotation" | "scale" | "scaleX" | "scaleY" | "tiltX" | "tiltY") {
                continue;
            }
            for w in tr.keys.windows(2).filter(|w| matches!(w[1].2.as_str(), "outBack" | "spring")) {
                let far = (0..=32)
                    .map(|i| w[0].0 + (w[1].0 - w[0].0) * i as f64 / 32.0)
                    .max_by(|a, b| (tr.at(*a) - w[0].1).abs().total_cmp(&(tr.at(*b) - w[0].1).abs()));
                keys.extend(far);
            }
        }
    }
    keys.push(end);
    let keys: Vec<f64> = dedupe(keys.into_iter().filter(|t| (0.0..=end).contains(t)).collect());
    let keys = if keys.len() > MAX_MOMENTS { spread(&keys, MAX_MOMENTS) } else { keys };
    let room = MAX_MOMENTS - keys.len();
    let every = (end / GRID).floor() as usize + 1;
    let grid = every.min(room);
    let step = if grid < every && grid > 1 { end / (grid - 1) as f64 } else { GRID };
    let mut all = keys;
    all.extend((0..grid).map(|i| i as f64 * step).filter(|t| *t <= end));
    let mut all = dedupe(all);
    all.truncate(MAX_MOMENTS);
    all
}

fn dedupe(mut times: Vec<f64>) -> Vec<f64> {
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    times
}

/// `count` of `items`, spread evenly, the first and last among them.
fn spread<T: Copy>(items: &[T], count: usize) -> Vec<T> {
    if items.len() <= count || count < 2 {
        return items.iter().copied().take(count).collect();
    }
    (0..count).map(|i| items[i * (items.len() - 1) / (count - 1)]).collect()
}

/// Where `holds` turns from false to true between `a` and `b`, to a millisecond.
fn switch(a: f64, b: f64, holds: &mut impl FnMut(f64) -> bool) -> f64 {
    let (mut lo, mut hi) = (a, b);
    let starts_true = holds(a);
    while hi - lo > 1e-3 {
        let mid = (lo + hi) / 2.0;
        if holds(mid) == starts_true {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

/// How long `holds` is true over the moments, and when it first is.
fn span_of(moments: &[f64], holds: &mut impl FnMut(f64) -> bool) -> (f64, Option<f64>) {
    let marks: Vec<bool> = moments.iter().map(|t| holds(*t)).collect();
    let mut total = 0.0;
    let mut first = marks.first().copied().unwrap_or(false).then(|| moments[0]);
    for i in 1..moments.len() {
        let (a, b) = (moments[i - 1], moments[i]);
        match (marks[i - 1], marks[i]) {
            (true, true) => total += b - a,
            (false, true) => {
                let s = switch(a, b, holds);
                total += b - s;
                first = first.or(Some(s));
            }
            (true, false) => total += switch(a, b, holds) - a,
            (false, false) => {}
        }
    }
    (total, first)
}

static CAPTION_TEXT: LazyLock<Mutex<Option<TextRenderer>>> = LazyLock::new(|| Mutex::new(None));

/// The captions on the canvas at timeline time `t_us`, as boxes in u.
fn captions_at(project: &Project, ids: &BTreeSet<&str>, t_us: i64, u_px: f32) -> Vec<[f32; 4]> {
    let mut text = CAPTION_TEXT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let text = text.get_or_insert_with(TextRenderer::new);
    crate::render::layer_bounds(project, t_us, text)
        .into_iter()
        .filter(|(id, _, _)| ids.contains(id.as_str()))
        .map(|(_, shown, _)| {
            let xs = shown.map(|p| p[0] / u_px);
            let ys = shown.map(|p| p[1] / u_px);
            let lo = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
            let hi = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
            [lo(xs), lo(ys), hi(xs), hi(ys)]
        })
        .collect()
}

fn round(t: f64) -> f64 {
    (t * 100.0).round() / 100.0
}

/// A progress or value to a thousandth, so the answer stays short.
fn share(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn text_of(n: &LNode) -> Option<String> {
    match &n.content {
        Content::Text { tl, .. } => Some(tl.runs.iter().map(|r| r.text.as_str()).collect()),
        _ => None,
    }
}

impl Graphic<'_> {
    fn findings(&self) -> Vec<Finding> {
        let laid = self.laid;
        let all = nodes(&laid.root);
        let moments = moments(laid);
        let seen: Vec<Vec<Option<Seen>>> = moments.iter().map(|t| self.walk(*t)).collect();
        let mut out = Vec::new();
        let mut found = |kind: &'static str, n: &LNode, at: f64, message: String| {
            out.push(Finding { kind, node: label(n), at: round(at), message });
        };
        let most = |n: &LNode| seen.iter().filter_map(|s| s[n.index]).map(|s| s.opacity).fold(0.0f32, f32::max);
        let safe = super::layout::Canvas::of(&self.project.canvas).safe();

        let caption_ids: BTreeSet<&str> = self
            .project
            .tracks
            .iter()
            .filter(|t| t.is_captions() && !t.hidden)
            .flat_map(|t| &t.clips)
            .filter(|c| {
                let (from, to) = (self.time_us(0.0), self.time_us(laid.duration));
                c.start_us < to && c.start_us + c.duration_us > from
            })
            .map(|c| c.id.as_str())
            .collect();
        let captions: Vec<Vec<[f32; 4]>> = if caption_ids.is_empty() {
            vec![Vec::new(); moments.len()]
        } else {
            moments.iter().map(|t| captions_at(self.project, &caption_ids, self.time_us(*t), laid.u_px)).collect()
        };
        past_edges(&laid.root, (0.0, 0.0), &mut Vec::new(), 0, &mut |n, message| found("past_edge", n, 0.0, message));
        let vertical = self.project.canvas.safe_area().is_some();
        let readable =
            |n: &LNode| text_size(n).map(|(size, min)| (size, if vertical { min.max(MIN_PHONE_U) } else { min }));
        let past_safe = |n: &LNode| {
            let mut past: Option<(f64, f32, &str)> = None;
            for (i, t) in moments.iter().enumerate() {
                let Some(s) = seen[i][n.index] else { continue };
                let (_, shown) = boxes(n, &s);
                if s.opacity >= 0.5 && area(shown) > 0.0 {
                    for (by, edge) in [
                        (safe[0] - shown[0], "left"),
                        (shown[2] - safe[2], "right"),
                        (safe[1] - shown[1], "top"),
                        (shown[3] - safe[3], "bottom"),
                    ] {
                        if by > SLACK && past.is_none_or(|p| by > p.1) {
                            past = Some((past.map_or(*t, |p| p.0), by, edge));
                        }
                    }
                }
            }
            past
        };
        for n in all.iter().copied() {
            let top = most(n);
            if is_image(n)
                && let Some((at, by, edge)) = past_safe(n)
            {
                found("outside_safe_area", n, at, format!("reaches {by:.0} u past the {edge} edge of the safe area"));
            }
            if is_text(n) {
                let past = past_safe(n);
                let mut small: Option<(f64, f32)> = None;
                let mut blurred: Option<(f64, f32)> = None;
                for (i, t) in moments.iter().enumerate() {
                    let Some(s) = seen[i][n.index] else { continue };
                    if let Some((size, min)) = readable(n)
                        && small.is_none()
                        && s.opacity >= 0.9 * top
                    {
                        let drawn = size * scale_of(s.world);
                        let later = self.walk(t + 0.05)[n.index].map_or(0.0, |s| scale_of(s.world));
                        let steady = (later - scale_of(s.world)).abs() < 0.01 * scale_of(s.world);
                        if steady && drawn < min - 0.5 {
                            small = Some((*t, drawn));
                        }
                    }
                    if blurred.is_none() && s.blur >= MAX_STILL_BLUR && s.opacity >= 0.5 && s.opacity >= 0.9 * top {
                        let later = self.walk(t + 0.05)[n.index].map_or(0.0, |s| s.blur);
                        if (later - s.blur).abs() < 0.01 * s.blur {
                            blurred = Some((*t, s.blur));
                        }
                    }
                }
                if let Some((at, by, edge)) = past {
                    found(
                        "outside_safe_area",
                        n,
                        at,
                        format!("reaches {by:.0} u past the {edge} edge of the safe area"),
                    );
                }
                if let (Some((at, drawn)), Some((_, min))) = (small, readable(n)) {
                    found(
                        "text_small",
                        n,
                        at,
                        format!("drawn at {drawn:.0} u, under the {min:.0} u it needs to be read"),
                    );
                }
                if let Some((at, by)) = blurred {
                    found(
                        "text_blurred",
                        n,
                        at,
                        format!(
                            "stays blurred by {by:.0} u while it shows; blur a text only while it comes in or leaves"
                        ),
                    );
                }
                if let Content::Text { tl, .. } = &n.content
                    && tl.cut
                {
                    found("text_cut", n, 0.0, "does not fit its lines and ends in an ellipsis".into());
                }
                if let Some(text) = text_of(n) {
                    let chars = text.trim().chars().count() as f64;
                    let need = (READ_BASE_S + chars / READ_CHARS_PER_S).max(MIN_READ_S);
                    let mut whole = |t: f64| {
                        self.walk(t)[n.index].is_some_and(|s| {
                            let (whole, shown) = boxes(n, &s);
                            let sharp = s.blur < MAX_STILL_BLUR;
                            top > 0.0
                                && s.opacity >= 0.9 * top
                                && s.words_done
                                && sharp
                                && area(shown) >= 0.98 * area(whole)
                        })
                    };
                    let (shown_for, first) = span_of(&moments, &mut whole);
                    if shown_for + 1e-3 < need {
                        found(
                            "reading_time",
                            n,
                            first.unwrap_or(0.0),
                            format!(
                                "shown whole for {:.1} s; its {chars:.0} characters need {:.1} s to read",
                                (shown_for * 10.0).floor() / 10.0,
                                (need * 10.0).ceil() / 10.0
                            ),
                        );
                    }
                }
            }
            if is_plate(n) {
                let inside: Vec<&LNode> = nodes(n).into_iter().skip(1).filter(|c| draws(c)).collect();
                let mut whole = |t: f64| {
                    let w = self.walk(t);
                    let plate = w[n.index].is_some_and(|s| {
                        let (whole, shown) = boxes(n, &s);
                        top > 0.0 && s.opacity >= 0.9 * top && area(shown) >= 0.98 * area(whole)
                    });
                    plate && !inside.iter().any(|c| w[c.index].is_some_and(|s| shows(c, &s, t)))
                };
                let mut content = |t: f64| {
                    let w = self.walk(t);
                    inside.iter().any(|c| w[c.index].is_some_and(|s| shows(c, &s, t)))
                };
                let (_, full) = span_of(&moments, &mut whole);
                let (_, first) = span_of(&moments, &mut content);
                if let Some(full) = full {
                    let empty = first.unwrap_or(laid.duration) - full;
                    if empty > MAX_EMPTY_S {
                        found("empty_plate", n, full, format!("shows empty for {empty:.1} s before its content"));
                    }
                }
                let windows: Vec<(&LNode, Vec<usize>)> = nodes(n)
                    .into_iter()
                    .skip(1)
                    .filter(|c| matches!(c.content, Content::Container { clip: true, .. }) && slides(c))
                    .map(|c| (c, nodes(c).into_iter().skip(1).map(|d| d.index).collect()))
                    .collect();
                let window_of = |c: &LNode| windows.iter().find(|(_, held)| held.contains(&c.index)).map(|(w, _)| *w);
                if let Some(held) = held(n) {
                    let mut sparse = |t: f64| {
                        let w = self.walk(t);
                        let Some(s) = w[n.index] else { return false };
                        let (whole, shown) = boxes(n, &s);
                        if top <= 0.0 || s.opacity < 0.9 * top || area(shown) < 0.98 * area(whole) {
                            return false;
                        }
                        let inner = [n.pad[3], n.pad[0], s.size.0 - n.pad[1], s.size.1 - n.pad[2]];
                        let room = s.rect(intersect(held, inner));
                        let filled = inside
                            .iter()
                            .filter_map(|c| {
                                let cs = w[c.index].filter(|cs| shows(c, cs, t))?;
                                let window = window_of(c).and_then(|win| Some((win, w[win.index]?)));
                                Some(window.map_or(boxes(c, &cs).1, |(win, ws)| boxes(win, &ws).1))
                            })
                            .reduce(hull);
                        filled.is_some_and(|f| area(intersect(f, room)) < MIN_FILLED * area(room))
                    };
                    let (sparse_for, first) = span_of(&moments, &mut sparse);
                    if sparse_for > MAX_SPARSE_S {
                        let message = match n.grow {
                            None => format!(
                                "shows largely empty for {sparse_for:.1} s while its content comes in; \"grow\": true \
                                 sizes it to what has come in"
                            ),
                            Some(_) => format!(
                                "shows largely empty for {sparse_for:.1} s although it grows: give what comes in later an \
                                 enter preset, and the containers inside it whose items come in one by one \"grow\": true"
                            ),
                        };
                        found("largely_empty", n, first.unwrap_or(0.0), message);
                    }
                }
            }
            self.motion_findings(n, &mut found);
        }

        let mut pairs: HashMap<(usize, usize), f64> = HashMap::new();
        let mut covered: HashMap<usize, f64> = HashMap::new();
        for (i, t) in moments.iter().enumerate() {
            let shown: Vec<(&LNode, [f32; 4])> = all
                .iter()
                .copied()
                .filter(|n| is_text(n) || is_plate(n) || is_image(n))
                .filter_map(|n| seen[i][n.index].filter(|s| s.opacity >= 0.5).map(|s| (n, boxes(n, &s).1)))
                .filter(|(_, b)| area(*b) > 0.0)
                .collect();
            for (a, (na, ba)) in shown.iter().enumerate() {
                if !is_text(na) {
                    continue;
                }
                for (nb, bb) in shown.iter().skip(a + 1).filter(|(n, _)| is_text(n)) {
                    let r = intersect(*ba, *bb);
                    if r[2] - r[0] > 2.0 && r[3] - r[1] > 2.0 {
                        pairs.entry((na.index, nb.index)).or_insert(*t);
                    }
                }
            }
            for (n, b) in &shown {
                let b = seen[i][n.index].map_or(*b, |s| shadowed(n, &s, *b));
                if captions[i].iter().any(|c| area(intersect(b, *c)) > 4.0) {
                    covered.entry(n.index).or_insert(*t);
                }
            }
        }
        let middle = |b: &[f32; 4]| (b[0] + b[2]) / 2.0;
        // A move in or out or a wipe may pass the middle or only come near it, so both where it comes closest and where it is
        // halfway through count.
        let beside: Vec<(f64, f32, f32)> = moments
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let root = seen[i][laid.root.index].filter(|s| s.opacity >= 0.5)?;
                let caption = middle(captions[i].first()?);
                Some((*t, caption - middle(&boxes(&laid.root, &root).0), caption))
            })
            .collect();
        let near = beside.iter().any(|b| b.1.abs() <= SLACK);
        let fills = laid.artboard[2] - laid.artboard[0] >= safe[2] - safe[0] - SLACK;
        if let Some(&(at, by, caption)) = beside.get(beside.len() / 2)
            && laid.centred
            && all.iter().any(|n| draws(n))
            && !near
            && !fills
            && by.abs() > SLACK
            && by.abs() <= MAX_NEAR_MISS_U
        {
            let most = 2.0 * (safe[2] - caption).min(caption - safe[0]);
            let message = format!(
                "its middle is {by:.0} u beside the captions'; add {by:.0} to the artboard's x offset and keep it at most \
                 {most:.0} u wide"
            );
            found("off_centre", &laid.root, at, message);
        }
        let by_index = |i: usize| all.iter().copied().find(|n| n.index == i);
        for ((a, b), at) in pairs {
            if let (Some(na), Some(nb)) = (by_index(a), by_index(b)) {
                found("overlap", na, at, format!("overlaps text \"{}\"", label(nb)));
            }
        }
        for (i, at) in covered {
            if let Some(n) = by_index(i) {
                found("covers_captions", n, at, "covers the captions".into());
            }
        }
        out.sort_by(|a, b| a.at.total_cmp(&b.at).then_with(|| a.node.cmp(&b.node)));
        out
    }

    fn motion_findings(&self, n: &LNode, found: &mut impl FnMut(&'static str, &LNode, f64, String)) {
        let visible = |t: f64| {
            drawn(n, t) && self.walk(t)[n.index].is_some_and(|s| s.opacity >= 0.5 && area(boxes(n, &s).1) > 0.0)
        };
        let mut quick: Vec<(f64, f64, Vec<&'static str>)> = Vec::new();
        for (name, tr, min) in tracks(n) {
            for w in tr.keys.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                let (dur, change) = (b.0 - a.0, (b.1 - a.1).abs());
                if min <= 0.0 || change < min || b.2 == "hold" {
                    continue;
                }
                if dur < MIN_MOVE_S - 1e-6 && (visible(a.0) || visible(b.0) || visible((a.0 + b.0) / 2.0)) {
                    match quick.iter_mut().find(|q| (q.0 - a.0).abs() < 1e-3) {
                        Some(q) => q.2.push(name),
                        None => quick.push((a.0, dur, vec![name])),
                    }
                }
            }
            let (limit, unit, shown) = match name {
                "x" | "y" => (MAX_JUMP_U_S, "u/s", 1.0),
                "rotation" | "tiltX" | "tiltY" => (MAX_JUMP_DEG_S, "°/s", 1.0),
                "scale" | "scaleX" | "scaleY" => (MAX_JUMP_SCALE_S, "%/s", 100.0),
                _ => continue,
            };
            let keys = &tr.keys;
            for (i, key) in keys.iter().enumerate() {
                if i > 0 && key.2 == "hold" {
                    continue;
                }
                let t = key.0;
                let gaps = [i.checked_sub(1).map(|p| t - keys[p].0), keys.get(i + 1).map(|k| k.0 - t)];
                let h = gaps.into_iter().flatten().fold(1.0f64 / 240.0, |h, gap| h.min(gap / 64.0)).max(1e-5);
                let before = if i == 0 { 0.0 } else { (tr.at(t) - tr.at(t - h)) / h };
                let after = if i + 1 == keys.len() { 0.0 } else { (tr.at(t + h) - tr.at(t)) / h };
                if (after - before).abs() <= limit {
                    continue;
                }
                if after.abs() > before.abs() {
                    let from_nothing = name.starts_with("scale") && key.1.abs() < 0.05;
                    if !from_nothing && visible(t + h) {
                        let v = after.abs() * shown;
                        let message =
                            format!("{name} starts at {v:.0} {unit} while it shows; ease it in, or start it hidden");
                        found("speed_jump", n, t, message);
                    }
                } else if visible(t - h) {
                    let v = before.abs() * shown;
                    found(
                        "speed_jump",
                        n,
                        t,
                        format!("{name} stops dead from {v:.0} {unit}; end it with out, outQuint or spring"),
                    );
                }
            }
        }
        if let (Some(w), Content::Text { .. }) = (&n.motion.words, &n.content)
            && w.dur < MIN_MOVE_S - 1e-6
        {
            quick.push((w.start, w.dur, vec!["words"]));
        }
        for (at, dur, what) in quick {
            found(
                "fast_move",
                n,
                at,
                format!(
                    "changes in {:.0} ms ({}); under 150 ms reads as a jump, entrances take 300 to 600 ms, exits 200 to 400",
                    dur * 1000.0,
                    what.join(", ")
                ),
            );
        }
    }

    fn motion(&self, times: &[f64]) -> Vec<NodeMotion> {
        let mut out = Vec::new();
        for n in nodes(&self.laid.root) {
            let spans = moves(n);
            let Some(&(enter, mut settle)) = spans.first() else { continue };
            for &(a, b) in &spans[1..] {
                if a <= settle + 1e-3 {
                    settle = settle.max(b);
                }
            }
            let duration = self.laid.duration;
            let (enter, settle) = (enter.clamp(0.0, duration), settle.clamp(0.0, duration));
            let m = &n.motion;
            let pos = |t: f64| (m.x(t) as f64, m.y(t) as f64, m.sx(t) as f64, m.sy(t) as f64);
            let (start, rest) = (pos(enter), pos(settle));
            let travel = ((rest.0 - start.0).powi(2) + (rest.1 - start.1).powi(2)).sqrt();
            let grow = (rest.2 - start.2).abs().max((rest.3 - start.3).abs());
            let mut overshoot: f64 = 0.0;
            let steps = ((settle - enter) * SAMPLES_PER_S).ceil().clamp(1.0, MAX_SAMPLES) as usize;
            for i in 0..=steps {
                let p = pos(enter + (settle - enter) * i as f64 / steps as f64);
                if travel > 1.0 {
                    let beyond = ((p.0 - rest.0) * (rest.0 - start.0) + (p.1 - rest.1) * (rest.1 - start.1)) / travel;
                    overshoot = overshoot.max(beyond / travel);
                }
                if grow > 0.01 {
                    let sign = if rest.2.max(rest.3) >= start.2.max(start.3) { 1.0 } else { -1.0 };
                    overshoot = overshoot.max(sign * (p.2.max(p.3) - rest.2.max(rest.3)) / grow);
                }
            }
            let (mut speed, mut scaling, mut turning, mut tilting) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let steps = (duration * SAMPLES_PER_S).ceil().clamp(1.0, MAX_SAMPLES) as usize;
            let step = duration / steps as f64;
            for i in 0..steps {
                let t = i as f64 * step;
                let (a, b) = (pos(t), pos(t + step));
                speed = speed.max(((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / step);
                scaling = scaling.max((b.2 - a.2).abs().max((b.3 - a.3).abs()) / step);
                turning = turning.max((m.rot(t + step) - m.rot(t)).abs() as f64 / step);
                let tilt = (m.tilt_x(t + step) - m.tilt_x(t)).abs().max((m.tilt_y(t + step) - m.tilt_y(t)).abs());
                tilting = tilting.max(tilt as f64 / step);
            }
            let trim = (!m.trim.is_empty() || m.trim_start.is_some())
                .then(|| times.iter().map(|t| m.trim(*t)).map(|(s, e)| [share(s as f64), share(e as f64)]).collect());
            let reveal = match (&m.words, &n.content) {
                (Some(w), Content::Text { tl, .. }) => {
                    let count = tl.words.len().max(1);
                    Some(
                        times
                            .iter()
                            .map(|t| {
                                share(
                                    (0..count)
                                        .map(|i| ((t - w.start - i as f64 * w.stagger) / w.dur).clamp(0.0, 1.0))
                                        .sum::<f64>()
                                        / count as f64,
                                )
                            })
                            .collect(),
                    )
                }
                _ if !m.wipe.is_empty() => {
                    Some(times.iter().map(|t| share(m.wipe(*t).map_or(1.0, |(p, _)| p as f64))).collect())
                }
                _ => None,
            };
            let value = match &n.content {
                Content::Number(num) => Some(times.iter().map(|t| share(m.value(*t, num.base))).collect()),
                _ => None,
            };
            out.push(NodeMotion {
                node: label(n),
                enter: round(enter),
                settle: round(settle),
                overshoot: (overshoot * 1000.0).round() / 10.0,
                peak_speed: speed.round(),
                peak_scale: (scaling > 0.01).then_some((scaling * 100.0).round()),
                peak_turn: (turning > 0.1).then_some(turning.round()),
                peak_tilt: (tilting > 0.1).then_some(tilting.round()),
                trim,
                reveal,
                value,
            });
        }
        out
    }

    /// Each text at the middle of the longest time it shows whole within the clip.
    fn texts(&self) -> Vec<TextShown> {
        let moments = moments(self.laid);
        let shown_from = self.clip.start_us;
        let shown_to = self.clip.start_us + self.clip.duration_us;
        let u = self.laid.u_px;
        let mut out = Vec::new();
        for n in nodes(&self.laid.root).into_iter().filter(|n| is_text(n)) {
            let walks: Vec<Option<Seen>> = moments.iter().map(|t| self.walk(*t)[n.index]).collect();
            let top = walks.iter().flatten().map(|s| s.opacity).fold(0.0f32, f32::max);
            let whole = |s: &Option<Seen>| {
                s.is_some_and(|s| {
                    let (whole, shown) = boxes(n, &s);
                    let sharp = s.blur < MAX_STILL_BLUR;
                    top > 0.0 && s.opacity >= 0.9 * top && s.words_done && sharp && area(shown) >= 0.98 * area(whole)
                })
            };
            let mut best: Option<(f64, f64)> = None;
            let mut run: Option<f64> = None;
            for (i, t) in moments.iter().enumerate() {
                let inside = (shown_from..shown_to).contains(&self.time_us(*t));
                match (whole(&walks[i]) && inside, run) {
                    (true, None) => run = Some(*t),
                    (false, Some(from)) => {
                        let span = (from, moments[i - 1]);
                        if best.is_none_or(|b| span.1 - span.0 > b.1 - b.0) {
                            best = Some(span);
                        }
                        run = None;
                    }
                    _ => {}
                }
            }
            if let (Some(from), Some(last)) = (run, moments.last()) {
                let span = (from, *last);
                if best.is_none_or(|b| span.1 - span.0 > b.1 - b.0) {
                    best = Some(span);
                }
            }
            let Some((a, b)) = best else { continue };
            let at = (a + b) / 2.0;
            let Some(s) = self.walk(at)[n.index] else { continue };
            let (_, shown) = boxes(n, &s);
            let color = match &n.content {
                Content::Text { tl, .. } => {
                    tl.runs.iter().max_by_key(|r| r.text.trim().chars().count()).map_or([1.0; 4], |r| r.color)
                }
                Content::Number(num) => num.color,
                _ => [1.0; 4],
            };
            out.push(TextShown {
                node: label(n),
                at: round(at),
                time_us: self.time_us(at).clamp(shown_from, shown_to - 1),
                rect: shown.map(|v| v * u),
                color: [color[0], color[1], color[2], color[3] * s.opacity],
            });
        }
        out
    }
}

/// Calls `f` with the graphic `clip` laid out on `project`, or returns `None` when it draws nothing.
fn with_graphic<T>(project: &Project, clip: &Clip, f: impl FnOnce(&Graphic) -> T) -> Option<T> {
    let parts = Parts::of(clip)?;
    let cues = cue_times(project, clip);
    let (_, laid) = laid_in(&mut state(), project, parts, &cues);
    let laid = laid.as_ref().as_ref().ok()?;
    let max_index = nodes(&laid.root).iter().map(|n| n.index).max().unwrap_or(0);
    let scene_start_us = clip.start_us - parts.offset_us;
    Some(f(&Graphic { laid, clip, project, scene_start_us, max_index }))
}

/// Findings of the graphic `clip`, at its keyframes and every 250 ms of its scene, at most 64 moments.
pub fn findings(project: &Project, clip: &Clip) -> Vec<Finding> {
    let mut out = with_graphic(project, clip, |g| g.findings()).unwrap_or_default();
    out.extend(three_findings(project, clip));
    out.extend(fields_findings(project, clip));
    out
}

/// What colour fields cannot settle on their own: words too long for their field or gone before they are read.
fn fields_findings(project: &Project, clip: &Clip) -> Vec<Finding> {
    let Some(built) = super::fields_of(project, clip) else { return Vec::new() };
    let mut out = Vec::new();
    let mut found = |kind, told: &super::fields::Told, message: String| {
        let at = (told.from * 100.0).round() / 100.0;
        out.push(Finding { kind, node: told.name.clone(), at, message });
    };
    for told in built.told() {
        if told.cut {
            found(
                "text_cut",
                told,
                format!("\"{}\" does not fit its field and ends in an ellipsis; shorten it", told.text),
            );
        }
        let chars = told.text.chars().count() as f64;
        let needed = (READ_BASE_S + chars / READ_CHARS_PER_S).max(MIN_READ_S);
        // Words are up a little before their beat lands and stay until the next one moves them.
        let shown = told.until - told.from + 0.35;
        if shown < 0.7 * needed {
            let why = format!("shows for {shown:.1} s, reading it takes {needed:.1} s; shorten it or start it earlier");
            found("reading_time", told, why);
        }
    }
    out
}

fn three_findings(project: &Project, clip: &Clip) -> Vec<Finding> {
    let Some(parts) = Parts::of(clip).filter(|_| super::has_three(clip)) else { return Vec::new() };
    let cues = cue_times(project, clip);
    let canvas = super::canvas_size(project);
    let ids: BTreeSet<&str> = project
        .tracks
        .iter()
        .filter(|t| t.is_captions() && !t.hidden)
        .flat_map(|t| &t.clips)
        .map(|c| c.id.as_str())
        .collect();
    let flat = parts.scene.get("root").is_some();
    let start = clip.start_us - parts.offset_us;
    // Laid out first: finding captions takes the same lock.
    let count = 60;
    let step = parts.scene_us / count;
    let captions: Vec<Vec<[f32; 4]>> = (0..count)
        .map(|k| {
            let found = captions_at(project, &ids, start + k * step + step / 2, 1.0);
            found
                .into_iter()
                .map(|r| [r[0] / canvas[0], r[1] / canvas[1], r[2] / canvas[0], r[3] / canvas[1]])
                .collect()
        })
        .collect();
    let mut state = state();
    let (key, _) = laid_in(&mut state, project, parts, &cues);
    let Some(built) = state.threes.get(&key).cloned() else { return Vec::new() };
    let at = |t: f64| captions[((t * 1e6) as i64 / step.max(1)).clamp(0, count - 1) as usize].clone();
    super::three::findings(&built, &mut state.fonts, canvas, flat, at)
        .into_iter()
        .map(|(kind, node, at, message)| Finding { kind, node, at, message })
        .collect()
}

/// Up to `count` timeline times across the part of the graphic its clip shows: its first and last frames, and the
/// starts, middles and ends of its moves.
pub fn sheet_times(project: &Project, clip: &Clip, count: usize) -> Vec<i64> {
    let frame = project.frame_duration_us().ceil() as i64;
    let (from, to) = (clip.start_us, clip.start_us + clip.duration_us - frame.max(1));
    let keys = with_graphic(project, clip, |g| {
        let mut keys = Vec::new();
        for n in nodes(&g.laid.root) {
            for (a, b) in moves(n) {
                keys.extend([g.time_us(a), g.time_us((a + b) / 2.0), g.time_us(b)]);
            }
        }
        keys
    })
    .unwrap_or_default();
    let keys = match (super::fields_of(project, clip), Parts::of(clip)) {
        (Some(built), Some(parts)) => {
            let start = clip.start_us - parts.offset_us;
            // On its way, landed and once its last words are in.
            let around = |t: f64| [t - 0.15, t + 0.35, t + 1.2].map(|t| start + (t * 1e6) as i64);
            built.times().into_iter().flat_map(around).collect()
        }
        _ => keys,
    };
    let mut times: Vec<i64> = keys.into_iter().filter(|t| (from..=to).contains(t)).collect();
    times.sort_unstable();
    let mut kept: Vec<i64> = Vec::new();
    for t in times {
        if kept.last().is_none_or(|k| t - k >= 150_000) {
            kept.push(t);
        }
    }
    let mut times = spread(&kept, count.saturating_sub(2));
    times.extend([from, to.max(from)]);
    times.sort_unstable();
    times.dedup();
    while times.len() < count.min(((to - from) / 200_000 + 1) as usize) {
        let Some(i) = (1..times.len()).max_by_key(|&i| times[i] - times[i - 1]) else { break };
        times.insert(i, (times[i - 1] + times[i]) / 2);
    }
    times
}

/// A part of a graphic that hides the picture under it: its box on the canvas in pixels (x, y, width, height), and
/// whether it is still moving `REST_S` later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub rect: [f32; 4],
    pub moving: bool,
}

const REST_S: f64 = 0.1;
/// Opacity at which a part hides what is under it.
const SOLID: f32 = 0.5;

/// How opaque the node itself paints: a text or number whole, a plate or shape by its fill; an outline hides nothing.
fn fill_alpha(n: &LNode) -> f32 {
    match &n.content {
        Content::Text { .. } | Content::Number(_) | Content::Image(_) => 1.0,
        Content::Container { bg: Some(shape), .. } | Content::Shape(shape) => shape.fill.map_or(0.0, |f| f[3]),
        _ => 0.0,
    }
}

/// What the graphic `clip` hides of the picture at timeline time `t_us`: its texts, numbers, and plates and shapes
/// filled at least half opaque, where they show at half opacity or more. Empty when it draws nothing.
pub fn solid_parts(project: &Project, clip: &Clip, t_us: i64) -> Vec<Solid> {
    with_graphic(project, clip, |g| {
        let t = (t_us - g.scene_start_us) as f64 / 1e6;
        let (now, later) = (g.walk(t), g.walk(t + REST_S));
        let u = g.laid.u_px;
        nodes(&g.laid.root)
            .into_iter()
            .filter_map(|n| {
                let s = now[n.index].filter(|s| drawn(n, t) && s.opacity * fill_alpha(n) >= SOLID)?;
                let shown = boxes(n, &s).1;
                if area(shown) <= 0.0 {
                    return None;
                }
                let moved = |l: Seen| boxes(n, &l).1.iter().zip(shown).any(|(a, b)| (a - b).abs() * u > 1.0);
                Some(Solid {
                    rect: [shown[0] * u, shown[1] * u, (shown[2] - shown[0]) * u, (shown[3] - shown[1]) * u],
                    moving: later[n.index].is_none_or(moved),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The part of the canvas the 3D scene of the graphic `clip` is drawn in, if it has one: left, top, width and height in
/// canvas pixels.
pub fn three_view(project: &Project, clip: &Clip) -> Option<[f32; 4]> {
    let three = Parts::of(clip)?.scene.get("three").filter(|t| !t.is_null())?;
    let share = |i: usize, whole: f32| three["view"][i].as_f64().map_or(whole, |v| v as f32);
    let [w, h] = super::canvas_size(project);
    Some([share(0, 0.0) * w, share(1, 0.0) * h, share(2, 1.0) * w, share(3, 1.0) * h])
}

/// Findings, motion numbers at `times_us` and the texts of the graphic `clip`, or `None` when it draws nothing.
pub fn inspect(project: &Project, clip: &Clip, times_us: &[i64]) -> Option<Inspection> {
    let parts = Parts::of(clip)?;
    let found = findings(project, clip);
    with_graphic(project, clip, |g| {
        let times: Vec<f64> = times_us.iter().map(|t| (t - g.scene_start_us) as f64 / 1e6).collect();
        Inspection {
            findings: found.clone(),
            motion: g.motion(&times),
            texts: g.texts(),
            without_texts: hide_texts(parts.scene, g.laid),
        }
    })
}

/// The scene with every text and number at opacity 0.
fn hide_texts(scene: &Value, laid: &Laid) -> Value {
    let mut scene = scene.clone();
    let root = if laid.portrait { scene.pointer_mut("/portrait/root") } else { scene.get_mut("root") };
    if let Some(root) = root {
        for n in nodes(&laid.root).into_iter().filter(|n| is_text(n)) {
            if let Some(node) = node_at(root, &n.path) {
                node["opacity"] = 0.into();
            }
        }
    }
    scene
}

/// The node at `path` (`root.children[1].children[0]`) under `root`.
fn node_at<'a>(root: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    let mut node = root;
    for part in path.strip_prefix("root")?.split(".children[").skip(1) {
        let i: usize = part.strip_suffix(']')?.parse().ok()?;
        node = node.get_mut("children")?.get_mut(i)?;
    }
    Some(node)
}

/// How much text of `color` stands out from the picture `rgba` (`width` pixels wide) behind it within `rect`, as the
/// WCAG contrast ratio: its median over the pixels, and the lowest of the darkest tenth.
pub fn contrast(rgba: &[u8], width: u32, rect: [f32; 4], color: [f32; 4]) -> Option<(f32, f32)> {
    let height = rgba.len() as u32 / 4 / width.max(1);
    let x0 = rect[0].floor().max(0.0) as u32;
    let y0 = rect[1].floor().max(0.0) as u32;
    let x1 = (rect[2].ceil().max(0.0) as u32).min(width);
    let y1 = (rect[3].ceil().max(0.0) as u32).min(height);
    let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let luminance = |r: f32, g: f32, b: f32| 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    let mut ratios = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * width + x) * 4) as usize;
            let bg = [rgba[i] as f32 / 255.0, rgba[i + 1] as f32 / 255.0, rgba[i + 2] as f32 / 255.0];
            let a = color[3].clamp(0.0, 1.0);
            let fg: [f32; 3] = std::array::from_fn(|k| color[k] * a + bg[k] * (1.0 - a));
            let (l1, l2) = (luminance(fg[0], fg[1], fg[2]), luminance(bg[0], bg[1], bg[2]));
            ratios.push((l1.max(l2) + 0.05) / (l1.min(l2) + 0.05));
        }
    }
    if ratios.is_empty() {
        return None;
    }
    ratios.sort_by(f32::total_cmp);
    Some((ratios[ratios.len() / 2], ratios[ratios.len() / 10]))
}
