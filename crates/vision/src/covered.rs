//! Text, stickers and graphics over a face: where a caption, title, sticker or motion graphic hides the speaker's eyes
//! or mouth, and the nearest place where it would not, inside what Reels and TikTok leave free on a vertical video. It
//! only reports; moving is an ordinary edit that the user or the agent chooses.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use nuzky_engine::{
    Project, Renderer, Wait,
    edit::{EditCmd, MAIN_TRACK},
    graphics::{
        self,
        check::{solid_parts, three_view},
    },
    matte::without_backgrounds,
    model::{AssetKind, Clip, ClipContent, Keyframe, TrackKind, Transform},
    render::layer_bounds,
    text::TextRenderer,
};
use serde::Serialize;

use crate::frame::{Frame, Rect};
use crate::models;
use crate::nets::Yunet;
use crate::reframe::update;
use crate::thumbnails::in_parallel;
use crate::timeline;

/// Looks at each text, sticker or graphic, at least one, further apart when there would be more than `MAX_LOOKS` in all.
const LOOK_EVERY_US: i64 = 500_000;
const MAX_LOOKS: usize = 1_200;
/// Long side of a look; YuNet finds faces down to about 10 px there.
const LOOK_SIDE: u32 = 512;
/// An overlay covering this share of the canvas or more is B-roll, a second camera or a full-screen card, which hides
/// the face on purpose.
const STICKER_MAX_AREA: f32 = 0.5;
/// The same for what an agent puts there: a square picture as wide as a vertical canvas is a card, no B-roll.
const CARD_MAX_AREA: f32 = 0.75;
/// Looks at what an agent has just placed, which has to answer at once.
const PLACED_LOOKS: i64 = 8;
/// A picture with no free place at its size is tried at these shares of it, down to this share of the canvas's shorter
/// side.
const SMALLER: [f32; 7] = [1.0, 0.85, 0.7, 0.6, 0.5, 0.4, 0.3];
const SMALLEST: f32 = 0.25;
/// Steps a suggested place is searched in, in canvas pixels on 1080 × 1920.
const STEP: f32 = 20.0 / 1080.0;
/// Room kept between a moved layer and the face, as a share of the canvas height.
const GAP: f32 = 0.02;

/// A text, sticker or graphic that hides a face for part of its time.
#[derive(Debug, Serialize)]
pub struct Covered {
    pub clip_id: String,
    /// `caption`, `text`, `sticker` or `graphic`.
    pub kind: &'static str,
    /// The text, the sticker's file name or the graphic's scene name.
    pub label: String,
    /// Timeline range where it covers the face.
    pub start_us: i64,
    pub end_us: i64,
    /// When it was seen over the face first, clear of its entry animation: the frame to show the user.
    pub time_us: i64,
    /// Eyes to mouth of the face, and the layer then (for a graphic, the box around what it draws): x, y, width,
    /// height in canvas pixels.
    pub face: [i64; 4],
    pub layer: [i64; 4],
    /// The nearest place free of the face for its whole time, a picture smaller when it has to be; none when there is no
    /// such place.
    pub suggestion: Option<Suggestion>,
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    /// The layer there, where it covered the face first.
    pub layer: [i64; 4],
    /// Moves it there, keyframes included, as one step.
    pub edits: Vec<EditCmd>,
}

struct Layer<'a> {
    clip: &'a Clip,
    kind: &'static str,
    label: String,
}

/// Every text, sticker and graphic on the timeline that hides a face, in timeline order.
pub fn covered_faces(
    project: &Project,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Covered>> {
    covered(project, None, STICKER_MAX_AREA, models_dir, cancel, progress)
}

/// The same for an agent, whose larger cards count too.
pub fn covered_by_cards(
    project: &Project,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Covered>> {
    covered(project, None, CARD_MAX_AREA, models_dir, cancel, progress)
}

/// The same for the first clips of `placed` alone, in a few looks: what an agent has just put over the picture.
pub fn placed_over_faces(
    project: &Project,
    placed: &[&str],
    models_dir: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<Covered>> {
    let placed = &placed[..placed.len().min(PLACED_LOOKS as usize)];
    covered(project, Some(placed), CARD_MAX_AREA, models_dir, cancel, &mut |_| {})
}

fn covered(
    project: &Project,
    placed: Option<&[&str]>,
    most: f32,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Covered>> {
    models::require(models::REFRAME, models_dir)?;
    let mut text = TextRenderer::new();
    let layers = layers(project, most, &mut text);
    let asked = |l: &Layer| placed.is_none_or(|ids| l.kind != CAPTION && ids.contains(&l.clip.id.as_str()));
    if !layers.iter().any(asked) {
        return Ok(Vec::new());
    }
    // The picture under them, where the face is looked for.
    let mut picture = without_backgrounds(project);
    picture.tracks.retain(|t| t.kind != TrackKind::Text);
    for track in &mut picture.tracks {
        track.clips.retain(|c| !layers.iter().any(|l| l.clip.id == c.id));
    }
    let total: i64 = layers.iter().filter(|l| asked(l)).map(|l| l.clip.duration_us).sum();
    let every = LOOK_EVERY_US.max(total / if placed.is_some() { PLACED_LOOKS } else { MAX_LOOKS as i64 });
    let looks: Vec<Vec<i64>> =
        layers.iter().map(|l| if asked(l) { times(l.clip, every) } else { Vec::new() }).collect();
    let mut all: Vec<i64> = looks.iter().flatten().copied().collect();
    all.sort_unstable();
    all.dedup();
    let size = timeline::size(&picture, LOOK_SIDE);
    let k = project.canvas.width as f32 / size.0 as f32;
    let faces = in_parallel(
        &all,
        cancel,
        progress,
        || Ok((Renderer::new().context("Starting frame renderer")?, Yunet::load(models_dir)?)),
        |(renderer, yunet), &t, cancel| {
            let rgba = renderer.render(&picture, t, size.0, size.1, Wait::Exact, false).context("Rendering a frame")?;
            Ok(yunet
                .detect(&Frame { width: size.0, height: size.1, rgba }, cancel)?
                .iter()
                .map(|d| eyes_to_mouth(&d.scaled(k)))
                .collect::<Vec<Rect>>())
        },
    )?;
    let area = free_area(project);
    let mut out = Vec::new();
    // Where the layers already given a place go, so two moved ones never land on each other.
    let mut shifts: Vec<(&str, [f32; 2], f32)> = Vec::new();
    // Stickers and graphics first: larger, they have fewer places to go.
    let mut order: Vec<usize> = (0..layers.len()).collect();
    order.sort_by_key(|&i| match layers[i].kind {
        STICKER => 0,
        GRAPHIC => 1,
        _ => 2,
    });
    for (layer, times) in order.iter().map(|&i| (&layers[i], &looks[i])) {
        // A few looks miss captions, which are of one line or two: each counts, with the face of the nearest look.
        let captions = layers.iter().filter(|l| placed.is_some() && l.kind == CAPTION && layer.kind != CAPTION);
        let middles = captions.map(|l| l.clip.start_us + l.clip.duration_us / 2);
        let (from, to) = (times.first().copied().unwrap_or(0), times.last().copied().unwrap_or(0));
        let mut when: Vec<i64> = times.iter().copied().chain(middles.filter(|t| (from..to).contains(t))).collect();
        when.sort_unstable();
        when.dedup();
        let samples: Vec<Sample> = when
            .iter()
            .filter_map(|t| {
                let look = times.iter().min_by_key(|look| look.abs_diff(*t))?;
                let bounds = layer_bounds(project, *t, &mut text);
                let parts = covers(project, layer, *t, &bounds)?;
                let others = layers
                    .iter()
                    .filter(|l| l.clip.id != layer.clip.id)
                    .filter_map(|l| {
                        let (d, k) = shifts
                            .iter()
                            .find(|(moved, ..)| *moved == l.clip.id)
                            .map_or(([0.0, 0.0], 1.0), |(_, d, k)| (*d, *k));
                        Some(covers(project, l, *t, &bounds)?.into_iter().map(move |p| shifted(scaled(p.rect, k), d)))
                    })
                    .flatten()
                    .collect();
                Some(Sample { t: *t, parts, faces: faces[all.binary_search(look).ok()?].clone(), others })
            })
            .collect();
        let over = |s: &Sample| s.faces.iter().copied().find(|f| s.parts.iter().any(|p| overlap(p.rect, *f)));
        let hit: Vec<(&Sample, Rect)> = samples.iter().filter_map(|s| Some((s, over(s)?))).collect();
        let (Some((first, _)), Some((last, _))) = (hit.first(), hit.last()) else { continue };
        // The frame to show: the first where the graphic has come to rest over the face, else the first at all.
        let &(shown, face) = hit.iter().find(|(s, _)| s.parts.iter().all(|p| !p.moving)).unwrap_or(&hit[0]);
        let clip = layer.clip;
        let half = every / 2;
        let rests = samples.iter().any(|s| s.parts.iter().any(|p| !p.moving));
        let sizes = if layer.kind == STICKER { &SMALLER[..] } else { &SMALLER[..1] };
        let side = project.canvas.width.min(project.canvas.height) as f32;
        let smaller = |k: f32| -> Option<([f32; 2], f32)> {
            let samples: Vec<Sample> = samples.iter().map(|s| s.smaller(k)).collect();
            let least =
                samples.iter().flat_map(|s| &s.parts).map(|p| p.rect[2].max(p.rect[3])).fold(f32::MAX, f32::min);
            let d =
                (k == 1.0 || least >= SMALLEST * side).then(|| place(&samples, area, layer.kind != STICKER, project));
            Some((d.flatten()?, k))
        };
        let suggestion = rests.then(|| sizes.iter().find_map(|&k| smaller(k))).flatten().map(|(d, k)| {
            shifts.push((&clip.id, d, k));
            Suggestion {
                layer: int(shifted(scaled(around(&shown.parts), k), d)),
                edits: moved(clip, [d[0] / project.canvas.width as f32, d[1] / project.canvas.height as f32], k),
            }
        });
        out.push(Covered {
            clip_id: clip.id.clone(),
            kind: layer.kind,
            label: layer.label.clone(),
            start_us: (first.t - half).max(clip.start_us),
            end_us: (last.t + half).min(clip.start_us + clip.duration_us),
            time_us: shown.t,
            face: int(face),
            layer: int(around(&shown.parts)),
            suggestion,
        });
    }
    out.sort_by_key(|c| c.start_us);
    Ok(out)
}

type Quad = [[f32; 2]; 4];

const STICKER: &str = "sticker";
const GRAPHIC: &str = "graphic";
const SHAPE: &str = "shape";
const CAPTION: &str = "caption";

/// Everything put over the picture and where it lies: the one rule for what takes a place, which new captions, the
/// video map and the answers of edits share. B-roll and full-screen cards take the whole picture on purpose, so only
/// what a card holds counts.
pub struct Overlays<'a> {
    project: &'a Project,
    layers: Vec<Layer<'a>>,
}

/// One of them at one moment.
pub struct Overlay<'a> {
    pub clip: &'a Clip,
    pub kind: &'static str,
    pub label: &'a str,
    pub rects: Vec<Rect>,
}

impl<'a> Overlays<'a> {
    pub fn of(project: &'a Project, text: &mut TextRenderer) -> Self {
        let mut layers = layers(project, STICKER_MAX_AREA, text);
        for track in project.tracks.iter().filter(|t| !t.hidden) {
            for clip in &track.clips {
                let (kind, label) = match &clip.content {
                    ClipContent::Shape { .. } => (SHAPE, SHAPE.to_owned()),
                    ClipContent::Graphic { scene, .. } => (GRAPHIC, graphics::name(scene).chars().take(60).collect()),
                    _ => continue,
                };
                if !layers.iter().any(|l| l.clip.id == clip.id) {
                    layers.push(Layer { clip, kind, label });
                }
            }
        }
        Self { project, layers }
    }

    /// All but the captions.
    pub(crate) fn things(&self) -> impl Iterator<Item = &Clip> {
        self.layers.iter().filter(|l| l.kind != CAPTION).map(|l| l.clip)
    }

    /// All but the captions, each with the box around it in the middle of its time.
    pub fn placed(&self, text: &mut TextRenderer) -> Vec<(Overlay<'_>, Rect)> {
        let things = self.layers.iter().filter(|l| l.kind != CAPTION);
        things
            .filter_map(|layer| {
                let middle = layer.clip.start_us + layer.clip.duration_us / 2;
                let rects = self.rects(layer, middle, &layer_bounds(self.project, middle, text));
                let parts: Vec<Part> = rects.iter().map(|&rect| Part { rect, moving: false }).collect();
                (!parts.is_empty()).then(|| {
                    (Overlay { clip: layer.clip, kind: layer.kind, label: &layer.label, rects }, around(&parts))
                })
            })
            .collect()
    }

    /// Those that show at `t`, given the `layer_bounds` of the project then.
    pub fn at(&self, t: i64, bounds: &[(String, Quad, Quad)]) -> Vec<Overlay<'_>> {
        let shown = self.layers.iter().filter(|l| l.clip.start_us <= t && t < l.clip.end_us());
        shown
            .filter_map(|layer| {
                let rects = self.small(self.rects(layer, t, bounds));
                let overlay = Overlay { clip: layer.clip, kind: layer.kind, label: &layer.label, rects };
                (!overlay.rects.is_empty()).then_some(overlay)
            })
            .collect()
    }

    /// Where `layer` lies at `t`, its parts on their way in or out left out once others rest.
    fn rects(&self, layer: &Layer, t: i64, bounds: &[(String, Quad, Quad)]) -> Vec<Rect> {
        let parts = covers(self.project, layer, t, bounds).unwrap_or_default();
        let rests = parts.iter().any(|p| !p.moving);
        let flat = parts.iter().filter(|p| !(p.moving && rests)).map(|p| p.rect);
        flat.chain(three_view(self.project, layer.clip)).collect()
    }

    /// Those of `rects` that leave most of the canvas free.
    fn small(&self, mut rects: Vec<Rect>) -> Vec<Rect> {
        let most = STICKER_MAX_AREA * (self.project.canvas.width * self.project.canvas.height) as f32;
        rects.retain(|r| r[2] * r[3] < most);
        rects
    }

    /// Where the clips of `changed` lie on another thing, each pair once. What is there on purpose is left out: a shape
    /// marks what is under it, a text whole on a plate or in the set of a graphic is its label, and a title behind the
    /// speaker lies under a picture as large as the canvas.
    pub fn collisions(&self, changed: &[&str], text: &mut TextRenderer) -> Vec<Collision> {
        let mut found = Vec::new();
        let things = |l: &&Layer| l.kind != CAPTION && l.kind != SHAPE;
        for layer in self.layers.iter().filter(things).filter(|l| changed.contains(&l.clip.id.as_str())) {
            let together = |o: &&Layer| {
                let (from, to) = common(layer.clip, o.clip);
                o.clip.id != layer.clip.id && to - from >= SHORTEST_COLLISION_US
            };
            let twice = |o: &&Layer| changed.contains(&o.clip.id.as_str()) && o.clip.id < layer.clip.id;
            for other in self.layers.iter().filter(things).filter(together).filter(|o| !twice(o)) {
                let (from, to) = common(layer.clip, other.clip);
                if self.meet(layer, other, text) {
                    let (from, to) = (from as f64 / 1e6, to as f64 / 1e6);
                    let said = format!("{layer} lies on {other} from {from:.1} to {to:.1} s");
                    found.push(Collision { on: other.clip.id.clone(), said });
                }
            }
            let captions: Vec<&Layer> = self.layers.iter().filter(|l| l.kind == CAPTION).filter(together).collect();
            let every = captions.len().div_ceil(CAPTIONS_TRIED).max(1);
            if let Some(other) = captions.into_iter().step_by(every).find(|o| self.meet(layer, o, text)) {
                let said =
                    format!("{layer} lies on the captions at {:.1} s", common(layer.clip, other.clip).0 as f64 / 1e6);
                found.push(Collision { on: CAPTION.into(), said });
            }
        }
        found
    }

    fn meet(&self, a: &Layer, b: &Layer, text: &mut TextRenderer) -> bool {
        let (from, to) = common(a.clip, b.clip);
        [2, 1, 3].map(|quarter| from + (to - from) * quarter / 4).into_iter().any(|t| {
            let bounds = layer_bounds(self.project, t, text);
            let place = |l: &Layer| bounds.iter().position(|(id, ..)| *id == l.clip.id);
            let (over, under) = if place(a) > place(b) { (a, b) } else { (b, a) };
            let rects = |l: &Layer| self.small(self.rects(l, t, &bounds));
            let plates = rects(under);
            rects(over).iter().any(|p| plates.iter().any(|q| meets(*p, *q) && !(under.kind == GRAPHIC && on(*p, *q))))
        })
    }
}

/// A thing that lies on another, or on the captions.
pub struct Collision {
    /// The other one's clip, or `caption`.
    pub on: String,
    /// In words, for an agent.
    pub said: String,
}

impl std::fmt::Display for Layer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} \"{}\" ({})", self.kind, self.label, self.clip.id)
    }
}

/// When both show.
fn common(a: &Clip, b: &Clip) -> (i64, i64) {
    (a.start_us.max(b.start_us), a.end_us().min(b.end_us()))
}

/// Captions looked at under one thing, spread over its time: they share one place.
const CAPTIONS_TRIED: usize = 12;
/// Two things that pass in a shorter time than this are one going as the other comes.
const SHORTEST_COLLISION_US: i64 = 200_000;
/// Share of the smaller of two things that must be under the other for them to collide.
const MEETS: f32 = 0.1;

fn size(r: Rect) -> f32 {
    r[2] * r[3]
}

fn meets(a: Rect, b: Rect) -> bool {
    shared(a, b) > MEETS * size(a).min(size(b))
}

/// Whether `a` lies whole on the larger `b`.
fn on(a: Rect, b: Rect) -> bool {
    shared(a, b) > 0.95 * size(a) && size(b) > 1.5 * size(a)
}

fn shared(a: Rect, b: Rect) -> f32 {
    let side = |i: usize| ((a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i])).max(0.0);
    side(0) * side(1)
}

struct Sample {
    t: i64,
    /// What the layer covers then: one box for a text or sticker, each part a graphic draws.
    parts: Vec<Part>,
    faces: Vec<Rect>,
    /// What the other texts, stickers and graphics cover then, which a moved layer must not cover either.
    others: Vec<Rect>,
}

impl Sample {
    /// With the layer at `k` of its size.
    fn smaller(&self, k: f32) -> Sample {
        let parts = self.parts.iter().map(|p| Part { rect: scaled(p.rect, k), ..*p }).collect();
        Sample { t: self.t, parts, faces: self.faces.clone(), others: self.others.clone() }
    }
}

#[derive(Clone, Copy)]
struct Part {
    rect: Rect,
    /// Part of a graphic's entrance, exit or other move, which may pass outside the safe area on its way.
    moving: bool,
}

/// What `layer` covers at `t` on the canvas, given the `bounds` of every layer then: the box of a text or sticker, the
/// solid parts of a graphic. None when it shows nothing.
fn covers(project: &Project, layer: &Layer, t: i64, bounds: &[(String, Quad, Quad)]) -> Option<Vec<Part>> {
    let (_, shown, _) = bounds.iter().find(|(id, ..)| *id == layer.clip.id)?;
    if layer.kind != GRAPHIC {
        return Some(vec![Part { rect: bbox(shown), moving: false }]);
    }
    let parts = solid(project, layer.clip, t);
    (!parts.is_empty()).then_some(parts)
}

fn solid(project: &Project, clip: &Clip, t: i64) -> Vec<Part> {
    solid_parts(project, clip, t).into_iter().map(|s| Part { rect: s.rect, moving: s.moving }).collect()
}

/// The texts, stickers and graphics of the visible tracks. A sticker is a picture over the main track smaller than
/// `most` of the canvas; a larger one is B-roll, and a graphic over half of it a full-screen card, which hide the face on
/// purpose.
fn layers<'a>(project: &'a Project, most: f32, text: &mut TextRenderer) -> Vec<Layer<'a>> {
    let canvas = (project.canvas.width * project.canvas.height) as f32;
    let mut layers = Vec::new();
    for track in project.tracks.iter().filter(|t| !t.hidden) {
        for clip in &track.clips {
            let layer = match (&clip.content, track.kind) {
                (ClipContent::Text { text, .. }, TrackKind::Text) => Layer {
                    clip,
                    kind: if track.is_captions() { CAPTION } else { "text" },
                    label: text.chars().take(60).collect(),
                },
                (ClipContent::Media { asset_id, .. }, TrackKind::Video) if track.id != MAIN_TRACK => {
                    let Some(asset) = project.asset(asset_id).filter(|a| a.kind != AssetKind::Audio) else { continue };
                    let middle = clip.start_us + clip.duration_us / 2;
                    let small = layer_bounds(project, middle, text)
                        .iter()
                        .find(|(id, ..)| *id == clip.id)
                        .is_some_and(|(_, shown, _)| bbox(shown)[2] * bbox(shown)[3] < most * canvas);
                    if !small {
                        continue;
                    }
                    Layer { clip, kind: STICKER, label: asset.name.clone() }
                }
                (ClipContent::Graphic { scene, .. }, TrackKind::Video) => {
                    let drawn = solid(project, clip, clip.start_us + clip.duration_us / 2);
                    if drawn.iter().any(|p| p.rect[2] * p.rect[3] >= STICKER_MAX_AREA * canvas) {
                        continue;
                    }
                    Layer { clip, kind: GRAPHIC, label: graphics::name(scene).chars().take(60).collect() }
                }
                _ => continue,
            };
            layers.push(layer);
        }
    }
    layers
}

/// Times to look at a clip, away from its entry and exit animations, which move and scale it.
fn times(clip: &Clip, every: i64) -> Vec<i64> {
    let (start, end) = (clip.start_us, clip.start_us + clip.duration_us);
    let from = start + clip.anim_in.map_or(0, |a| a.duration_us);
    let to = end - clip.anim_out.map_or(0, |a| a.duration_us);
    let (from, to) = if from < to { (from, to) } else { (start, end) };
    let n = ((to - from) / every).max(1);
    (0..n).map(|i| from + (2 * i + 1) * (to - from) / (2 * n)).collect()
}

/// Eyebrows to lower lip, across both eyes: the part of a face a caption must not hide, measured from the eyes and
/// mouth so it fits a face of any size. A chin or forehead behind text is how captions on reels usually sit.
pub(crate) fn eyes_to_mouth(face: &crate::nets::Detection) -> Rect {
    let [right_eye, left_eye, _, right_mouth, left_mouth] = face.points;
    let eyes = (right_eye[1] + left_eye[1]) / 2.0;
    let mouth = (right_mouth[1] + left_mouth[1]) / 2.0;
    let d = (mouth - eyes).abs().max(1.0);
    let xs = face.points.map(|p| p[0]);
    let left = xs.into_iter().fold(f32::INFINITY, f32::min) - 0.3 * d;
    let right = xs.into_iter().fold(f32::NEG_INFINITY, f32::max) + 0.3 * d;
    let (top, bottom) = (eyes.min(mouth) - 0.4 * d, eyes.max(mouth) + 0.3 * d);
    [left, top, right - left, bottom - top]
}

/// Where a layer may go: what Reels and TikTok leave free on a vertical canvas, else the canvas.
fn free_area(project: &Project) -> Rect {
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    project.canvas.safe_area().map_or([0.0, 0.0, w, h], |a| [a.left, a.top, a.right - a.left, a.bottom - a.top])
}

/// The nearest shift, in canvas pixels, that keeps the layer clear of every face and other layer at every look
/// and wholly inside `area` wherever it rests. Text moves only up or down when it can, as captions are centred.
fn place(samples: &[Sample], area: Rect, upright_first: bool, project: &Project) -> Option<[f32; 2]> {
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    let gap = GAP * h;
    let free = |d: [f32; 2]| {
        samples.iter().flat_map(|s| s.parts.iter().map(move |p| (s, p))).all(|(s, p)| {
            let r = shifted(p.rect, d);
            (p.moving || (0..2).all(|i| r[i] >= area[i] && r[i] + r[i + 2] <= area[i] + area[i + 2]))
                && s.faces.iter().all(|f| !overlap(r, [f[0] - gap, f[1] - gap, f[2] + 2.0 * gap, f[3] + 2.0 * gap]))
                && s.others.iter().all(|o| !overlap(r, *o))
        })
    };
    let step = STEP * w.min(h);
    let steps = |side: f32| {
        let n = (side / step) as i32;
        (-n..=n).map(move |i| i as f32 * step)
    };
    let nearest = |candidates: Vec<[f32; 2]>| {
        candidates.into_iter().filter(|d| free(*d)).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
    };
    let upright = upright_first.then(|| nearest(steps(h).map(|dy| [0.0, dy]).collect())).flatten();
    upright.or_else(|| nearest(steps(w).flat_map(|dx| steps(h).map(move |dy| [dx, dy])).collect()))
}

/// The edits that shift a clip by `d`, in fractions of the canvas, at `k` of its size: its transform, or every keyframe,
/// which replace it.
fn moved(clip: &Clip, [dx, dy]: [f32; 2], k: f32) -> Vec<EditCmd> {
    let shift = |t: &Transform| Transform { x: t.x + dx, y: t.y + dy, scale: t.scale * k, ..t.clone() };
    if clip.keyframes.is_empty() {
        let (ClipContent::Media { transform, .. }
        | ClipContent::Text { transform, .. }
        | ClipContent::Graphic { transform, .. }) = &clip.content
        else {
            return Vec::new();
        };
        return vec![update(&clip.id, shift(transform))];
    }
    let keyframes = clip.keyframes.iter().map(|k| Keyframe { transform: shift(&k.transform), ..*k }).collect();
    vec![EditCmd::SetKeyframes { clip_id: clip.id.clone(), keyframes }]
}

pub(crate) fn bbox(quad: &Quad) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for [x, y] in quad {
        (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
    }
    [x0, y0, x1 - x0, y1 - y0]
}

/// The box around all of `parts`.
fn around(parts: &[Part]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in parts {
        let r = p.rect;
        (x0, y0, x1, y1) = (x0.min(r[0]), y0.min(r[1]), x1.max(r[0] + r[2]), y1.max(r[1] + r[3]));
    }
    [x0, y0, x1 - x0, y1 - y0]
}

pub(crate) fn shifted(r: Rect, [dx, dy]: [f32; 2]) -> Rect {
    [r[0] + dx, r[1] + dy, r[2], r[3]]
}

/// `k` of the size, around the same middle.
fn scaled(r: Rect, k: f32) -> Rect {
    [r[0] + r[2] * (1.0 - k) / 2.0, r[1] + r[3] * (1.0 - k) / 2.0, r[2] * k, r[3] * k]
}

pub(crate) fn overlap(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn int(r: Rect) -> [i64; 4] {
    r.map(|v| v.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(rect: Rect, faces: Vec<Rect>) -> Sample {
        Sample { t: 0, parts: vec![Part { rect, moving: false }], faces, others: Vec::new() }
    }

    #[test]
    fn a_caption_over_the_mouth_moves_the_shortest_way_clear_of_it_and_stays_in_the_safe_area() {
        let project = Project::new("covered");
        let area = free_area(&project);
        // A 1080 × 1920 reel: eyes to mouth from 850 to 1250 px, a caption 120 px tall across the middle at 1190.
        let face = [380.0, 850.0, 320.0, 400.0];
        let caption = [180.0, 1190.0, 720.0, 120.0];
        let d = place(&[sample(caption, vec![face])], area, true, &project).unwrap();
        assert_eq!(d[0], 0.0, "a caption only moves up or down: {d:?}");
        let moved = shifted(caption, d);
        assert!(!overlap(moved, face) && moved[1] >= face[1] + face[3] + GAP * 1920.0, "{moved:?}");
        assert!(moved[1] + moved[3] <= area[1] + area[3], "below the buttons: {moved:?}");
        // With the space below the face taken, it goes above it, under the top of the safe area.
        let low = [380.0, 1000.0, 320.0, 400.0];
        let d = place(&[sample(caption, vec![low])], area, true, &project).unwrap();
        let moved = shifted(caption, d);
        assert!(moved[1] + moved[3] <= low[1] && moved[1] >= area[1], "{moved:?}");
        // A face filling the whole safe area leaves no place, and a text wider than it has none either.
        assert!(place(&[sample(caption, vec![area])], area, true, &project).is_none());
        assert!(place(&[sample([90.0, 1190.0, 900.0, 120.0], vec![face])], area, true, &project).is_none());
    }

    #[test]
    fn a_picture_with_no_room_at_its_size_goes_beside_the_face_smaller() {
        let project = Project::new("covered");
        let area = free_area(&project);
        // A close face, captions under it, and a square picture over the mouth, as an agent put it.
        let mut over = sample([238.0, 504.0, 605.0, 605.0], vec![[323.0, 235.0, 289.0, 309.0]]);
        over.others.push([150.0, 1180.0, 780.0, 130.0]);
        assert!(place(&[over.smaller(1.0)], area, false, &project).is_none());
        let small = over.smaller(0.85);
        assert_eq!(around(&small.parts)[2].round(), 514.0);
        let d = place(&[small], area, false, &project).unwrap();
        let there = shifted(scaled(over.parts[0].rect, 0.85), d);
        assert!(!overlap(there, over.faces[0]) && !overlap(there, over.others[0]), "{there:?}");
    }

    #[test]
    fn everything_over_the_picture_takes_its_place_and_says_what_it_lies_on() {
        use nuzky_engine::edit::EditCmd;
        let mut project = Project::new("over");
        let mut add = |edit: serde_json::Value| {
            let edit: EditCmd = serde_json::from_value(edit).unwrap();
            project.apply(edit).unwrap().select[0].clone()
        };
        let style = serde_json::to_value(&nuzky_engine::edit::caption_presets()[0].style).unwrap();
        let text = |start: i64, text: &str| serde_json::json!({"type": "addText", "startUs": start, "text": text, "style": style});
        let title = add(text(0, "The spotlight effect"));
        let other = add(text(1_000_000, "Another one"));
        let later = add(text(20_000_000, "Much later"));
        let plate = add(serde_json::json!({"type": "addGraphic", "startUs": 40_000_000, "durationUs": 4_000_000,
            "scene": {"name": "Plate", "artboard": {"anchor": "top"},
                "root": {"type": "box", "fill": "#202020", "padding": 40, "w": 600, "h": 200}}}));
        let add_at = |project: &mut Project, start: i64, y: f32| {
            let added = project.apply(serde_json::from_value::<EditCmd>(text(start, "A label")).unwrap()).unwrap();
            let id = added.select[0].clone();
            let place = Transform { y, ..Transform::default() };
            project.apply(update(&id, place)).unwrap();
            id
        };
        let mut text = TextRenderer::new();
        let overlays = Overlays::of(&project, &mut text);
        let said = overlays.collisions(&[&title], &mut text);
        assert!(said.len() == 1 && said[0].said.contains("\"Another one\"") && said[0].on == other);
        assert_eq!(overlays.collisions(&[&title, &other], &mut text).len(), 1, "each pair once");
        assert!(overlays.collisions(&[&later], &mut text).is_empty(), "nothing else shows then");
        let placed = overlays.placed(&mut text);
        let (_, [_, top, wide, high]) = *placed.iter().find(|(o, _)| o.clip.id == plate).unwrap();
        assert!(wide > 700.0 && high > 200.0 && top > 100.0, "{top} {wide} {high}");
        let at = 41_000_000;
        assert_eq!(overlays.at(at, &layer_bounds(&project, at, &mut text)).len(), 1);
        // A title on the plate is its label; one that hangs over its edge is not.
        let share = |y: f32| y / project.canvas.height as f32 - 0.5;
        let (middle, bottom) = (share(top + high / 2.0), share(top + high));
        let label = add_at(&mut project, 41_000_000, middle);
        let overlays = Overlays::of(&project, &mut text);
        assert!(overlays.collisions(&[&label], &mut text).is_empty(), "a label on purpose");
        let edge = add_at(&mut project, 43_200_000, bottom);
        let overlays = Overlays::of(&project, &mut text);
        let on: Vec<String> = overlays.collisions(&[&edge], &mut text).into_iter().map(|c| c.on).collect();
        assert_eq!(on, [plate, label], "half off the plate, and over its label");
        let scene = serde_json::json!({"type": "addGraphic", "startUs": 60_000_000, "durationUs": 4_000_000, "scene": {
            "name": "Set", "three": {"view": [0.0, 0.0, 1.0, 0.42], "background": "#101018",
                "objects": [{"type": "sphere", "color": "#ff5040"}]}}});
        let set = project.apply(serde_json::from_value::<EditCmd>(scene).unwrap()).unwrap().select[0].clone();
        let overlays = Overlays::of(&project, &mut text);
        let placed = overlays.placed(&mut text);
        let (_, view) = placed.iter().find(|(o, _)| o.clip.id == set).unwrap();
        assert_eq!(view.map(f32::round), [0.0, 0.0, 1080.0, 806.0], "a 3D scene takes the part it is drawn in");
    }

    #[test]
    fn moving_shifts_the_transform_or_every_keyframe() {
        let key =
            |t_us, y| Keyframe { t_us, transform: Transform { y, ..Transform::default() }, ease: Default::default() };
        let mut clip = Clip::new(
            "c".into(),
            0,
            1_000_000,
            ClipContent::Text {
                text: "hi".into(),
                style: nuzky_engine::edit::caption_presets()[0].style.clone(),
                transform: Transform { y: 0.15, ..Transform::default() },
                words: Vec::new(),
            },
        );
        let edits = moved(&clip, [0.0, 0.1], 1.0);
        let [EditCmd::UpdateClip { transform: Some(t), .. }] = edits.as_slice() else { panic!() };
        assert!((t.y - 0.25).abs() < 1e-6);
        clip.keyframes = vec![key(0, 0.0), key(500_000, 0.2)];
        let edits = moved(&clip, [0.05, -0.1], 1.0);
        let [EditCmd::SetKeyframes { keyframes, .. }] = edits.as_slice() else { panic!() };
        assert!(
            keyframes.iter().zip([-0.1, 0.1]).all(|(k, y)| (k.transform.y - y).abs() < 1e-6 && k.transform.x == 0.05)
        );
        let graphic = Clip::new(
            "g".into(),
            0,
            1_000_000,
            ClipContent::Graphic {
                scene: serde_json::json!({"root": {"type": "text", "text": "hi"}}),
                values: Default::default(),
                cues: Vec::new(),
                scene_us: 1_000_000,
                offset_us: 0,
                transform: Transform { x: 0.2, ..Transform::default() },
            },
        );
        let edits = moved(&graphic, [0.0, 0.1], 1.0);
        let [EditCmd::UpdateClip { transform: Some(t), .. }] = edits.as_slice() else { panic!() };
        assert!((t.x - 0.2).abs() < 1e-6 && (t.y - 0.1).abs() < 1e-6);
    }
}
