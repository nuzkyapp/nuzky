//! Reframe: the canvas in a new shape, with the picture of each video and image clip placed to keep the
//! speaker's face in it, or in a screen recording the pointer. The face is looked for twice a second in the clip as
//! recorded; the picture holds still while the face stays near where it was put and catches up on a smooth curve once
//! it leaves. A cut inside a clip, found between the frames read on the way, starts a shot that is framed on its own and
//! jumps with the cut, and black bars of a letterboxed film are cropped away. The result is plain keyframes, so a cut
//! between clips jumps to the next clip's framing and everything stays editable.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use nuzky_engine::{
    Project, Renderer, Wait,
    check::picture_difference,
    edit::EditCmd,
    effects::framing_at,
    layout::{self, base, covering, fitted},
    model::{Asset, AssetKind, Background, Canvas, Clip, ClipContent, Crop, Ease, Keyframe, Transform},
    pointer::Pointer,
};

use crate::clicks;
use crate::frame::Frame;
use crate::models;
use crate::nets::{Yunet, check_cancel};
use crate::thumbnails::in_parallel;

/// One look every half second; a longer timeline is looked at more sparsely instead of for longer.
pub(crate) const LOOK_EVERY_US: i64 = 500_000;
const MAX_LOOKS: usize = 1_200;
/// Long side of a look; YuNet finds faces down to about 10 px there.
const LOOK_SIDE: u32 = 512;
/// How far the face may move, as a share of the canvas across and down, before the picture follows it.
pub(crate) const DEAD_ZONE: [f32; 2] = [0.08, 0.06];
/// How long the picture takes to catch up with the face.
const PAN_US: i64 = 600_000;

/// What a reframe changes, as one edit: the canvas, and the transform and keyframes of each clip.
pub struct Reframe {
    pub commands: Vec<EditCmd>,
    /// Clips placed to follow a face, or a screen recording's pointer.
    pub followed: Vec<String>,
    /// Clips without a face anywhere, centred.
    pub centred: Vec<String>,
}

/// A face in a look, in fractions of the picture.
#[derive(Clone, Copy, Debug)]
struct Face {
    at: [f32; 2],
    area: f32,
    /// Its width, in fractions of the picture's.
    width: f32,
}

/// Changes the canvas to `width`×`height` and places the clips `clip_ids`, by default every video and image clip of
/// the main track and any other that filled the canvas, to follow a face its crop leaves visible; their Stack copies
/// go. A clip's zoom beyond filling the canvas stays, and so do its opacity and crop, widened to leave out black bars;
/// it is set upright and its keyframes are replaced.
pub fn reframe(
    project: &Project,
    models_dir: &Path,
    (width, height): (u32, u32),
    clip_ids: Option<&[String]>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Reframe> {
    models::require(models::REFRAME, models_dir)?;
    let clips = layout::targets(project, clip_ids)?;
    let copies = layout::stack_copies(project, &clips.iter().map(|(clip, _)| clip.id.clone()).collect::<Vec<_>>());
    if let Some((_, asset)) = clips.iter().find(|(_, asset)| !Path::new(&asset.path).is_file()) {
        bail!("MEDIA_MISSING: {}", asset.path);
    }
    let mut canvas = project.canvas.clone();
    (canvas.width, canvas.height) = (width & !1, height & !1);
    let total: i64 = clips.iter().map(|(clip, _)| clip.duration_us).sum();
    let every = LOOK_EVERY_US.max(total / MAX_LOOKS as i64);
    let solos: Vec<_> = clips.iter().map(|(clip, asset)| solo(project, clip, asset, LOOK_SIDE)).collect();
    // A screen recording follows the pointer it kept, not a face.
    let pointers: Vec<Option<Pointer>> = clips.iter().map(|(_, asset)| Pointer::of(asset)).collect();
    // Each look also draws the frames its decoder reads on the way from the look before, from the clip's start for
    // the first and on to its end for the last, so a cut anywhere is found without seeking again.
    let steps: Vec<i64> = clips.iter().map(|(_, asset)| frame_step(asset, every)).collect();
    let looks: Vec<(usize, i64, i64, i64)> = clips
        .iter()
        .enumerate()
        .filter(|(i, _)| pointers[*i].is_none())
        .flat_map(|(i, (clip, asset))| {
            let times = times(clip, asset, every);
            let (step, last) = (steps[i], times.len() - 1);
            let from: Vec<i64> = std::iter::once(0).chain(times.iter().map(|u| u + step)).collect();
            let still = asset.kind == AssetKind::Image;
            times.into_iter().enumerate().map(move |(k, u)| match still {
                true => (i, u, u, u + 1),
                false => (i, u, from[k], if k == last { clip.duration_us } else { u + 1 }),
            })
        })
        .collect();
    let found = in_parallel(
        &looks,
        cancel,
        &mut |p| progress(p * 0.9),
        || Ok((Renderer::new().context("Starting frame renderer")?, Yunet::load(models_dir)?)),
        |(renderer, yunet), &(i, u, from, until), cancel| {
            let (solo, size) = &solos[i];
            let mut frames = Vec::new();
            for t in (from..u).step_by(steps[i] as usize) {
                frames.push((t, small(renderer, solo, *size, t, cancel)?));
            }
            let (look, frame) = look_at(renderer, yunet, solo, *size, u, cancel)?;
            frames.push((u, frame.resized(THUMB.0, THUMB.1).rgba));
            // The last look reads on to the clip's last moment, so a cut in its last frame is found too.
            let mut tail: Vec<i64> = (u + steps[i]..until).step_by(steps[i] as usize).collect();
            if until - 1 > tail.last().copied().unwrap_or(u) {
                tail.push(until - 1);
            }
            for t in tail {
                frames.push((t, small(renderer, solo, *size, t, cancel)?));
            }
            Ok((look, frames))
        },
    )?;
    // Where each cut is between two of the small frames, then to the microsecond.
    let rough: Vec<(usize, i64, i64)> = (0..clips.len())
        .flat_map(|i| {
            let frames: Vec<&(i64, Vec<u8>)> =
                looks.iter().zip(&found).filter(|((c, ..), _)| *c == i).flat_map(|(_, (_, f))| f).collect();
            cuts(&frames).into_iter().map(move |(a, b)| (i, a, b))
        })
        .collect();
    let narrowed = in_parallel(
        &rough,
        cancel,
        &mut |p| progress(0.9 + p * 0.07),
        || Renderer::new().context("Starting frame renderer"),
        |renderer, &(i, a, b), cancel| {
            let (solo, size) = &solos[i];
            narrow(a, b, &mut |u| small(renderer, solo, *size, u, cancel))
        },
    )?;
    // A shot too short for any look between its cuts gets one of its own.
    let shots: Vec<Vec<(i64, i64)>> = (0..clips.len())
        .map(|i| {
            let cuts: Vec<i64> =
                rough.iter().zip(&narrowed).filter(|((c, ..), _)| *c == i).map(|(_, cut)| cut.1).collect();
            let ends = cuts.iter().copied().chain([clips[i].0.duration_us]);
            std::iter::once(0).chain(cuts.iter().copied()).zip(ends).collect()
        })
        .collect();
    let extra: Vec<(usize, i64)> = shots
        .iter()
        .enumerate()
        .filter(|(i, _)| pointers[*i].is_none())
        .flat_map(|(i, shots)| {
            let looked: Vec<i64> = looks.iter().filter(|l| l.0 == i).map(|l| l.1).collect();
            shots
                .iter()
                .filter(move |(start, end)| !looked.iter().any(|u| (start..end).contains(&u)))
                .map(move |(start, end)| (i, start + (end - start) / 2))
                .collect::<Vec<_>>()
        })
        .collect();
    let extra_found = in_parallel(
        &extra,
        cancel,
        &mut |p| progress(0.97 + p * 0.03),
        || Ok((Renderer::new().context("Starting frame renderer")?, Yunet::load(models_dir)?)),
        |(renderer, yunet), &(i, u), cancel| Ok(look_at(renderer, yunet, &solos[i].0, solos[i].1, u, cancel)?.0),
    )?;
    let mut out = Reframe {
        commands: [
            (!copies.is_empty()).then_some(EditCmd::DeleteClips { clip_ids: copies }),
            Some(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None }),
        ]
        .into_iter()
        .flatten()
        .collect(),
        followed: Vec::new(),
        centred: Vec::new(),
    };
    for (i, (clip, asset)) in clips.iter().enumerate() {
        // A recording's zooms on clicks are keyframes around its framing, which its transform keeps.
        let base = if pointers[i].is_some() { clicks::framing(clip) } else { base(clip) };
        if let Some(pointer) = &pointers[i] {
            // A screen recording fills the frame, follows the pointer and zooms in on its clicks.
            let placement = Placement::new(&project.canvas, &canvas, asset, &base);
            let [x, y] = placement.centred();
            let framed = Transform { x, y, scale: placement.scale, rotation: 0.0, ..base };
            let plan = clicks::plan_for(&canvas, clip, asset, pointer, &framed, None, None)?;
            out.commands.extend(plan.commands);
            out.followed.push(clip.id.clone());
            continue;
        }
        let mut mine: Vec<(i64, &Look)> = looks
            .iter()
            .zip(&found)
            .filter(|((c, ..), _)| *c == i)
            .map(|((_, u, ..), (l, _))| (*u, l))
            .chain(extra.iter().zip(&extra_found).filter(|((c, _), _)| *c == i).map(|((_, u), l)| (*u, l)))
            .collect();
        mine.sort_by_key(|(u, _)| *u);
        let mut keyframes: Vec<Keyframe> = Vec::new();
        let mut first: Option<Transform> = None;
        let mut held: Option<(Transform, [f32; 2])> = None;
        let mut any_face = false;
        // A shot starts with its first frame, so it is never drawn in the old framing, as an export draws it at its
        // own time.
        for &(start, end) in &shots[i] {
            let shot_looks: Vec<&(i64, &Look)> = mine.iter().filter(|(u, _)| (start..end).contains(u)).collect();
            let Some(&&(look, _)) = shot_looks.first() else { continue };
            // The shot's own framing: after a reframe each shot has its own crop and zoom, which a second one keeps.
            let own = if clip.keyframes.is_empty() { base } else { framing_at(clip, clip.start_us + look) };
            // Black bars around the picture are left out, as is what the clip's crop leaves out. A shot too dark to
            // tell its bars from its picture takes the narrowest of the clip's.
            let bars: Vec<Crop> = shot_looks.iter().filter_map(|(_, l)| l.bars).collect();
            let bars = if bars.is_empty() { mine.iter().filter_map(|(_, l)| l.bars).collect() } else { bars };
            let crop = without_bars(own.crop, bars.into_iter());
            let placement = Placement::cropped(&project.canvas, &canvas, asset, &own, crop);
            // Only the faces the crop leaves can be followed.
            let [left, top, right, bottom] = placement.visible;
            let shown = |f: &&Face| (left..=right).contains(&f.at[0]) && (top..=bottom).contains(&f.at[1]);
            let (times, faces): (Vec<i64>, Vec<Vec<Face>>) =
                shot_looks.iter().map(|(u, l)| (*u, l.faces.iter().filter(shown).copied().collect())).unzip();
            let followed = follow(&faces);
            let track = smooth(&followed.iter().map(|f| f.map(|f| f.at)).collect::<Vec<_>>());
            any_face |= track.is_some();
            // A face too wide for the room around where faces go is put further in, and the picture holds still only
            // while it stays whole in the frame.
            let (aim, dead_zone) = room_for(&placement, followed.iter().flatten().map(|f| f.width));
            let positions: Vec<[f32; 2]> = match &track {
                Some(track) => track.iter().map(|&face| placement.position(face, aim)).collect(),
                None => vec![placement.centred(); times.len()],
            };
            // Upright, as the picture is placed to fill the frame.
            let at = |[x, y]: [f32; 2]| Transform { x, y, scale: placement.scale, rotation: 0.0, crop, ..base };
            // A new shot keeps the framing when its face is where the last one was, and else jumps with the cut.
            let from = match held {
                Some((before, p)) if at(p) == before && within(p, positions[0], dead_zone) => p,
                _ => positions[0],
            };
            match held {
                None => first = Some(at(from)),
                Some((before, _)) if before != at(from) => {
                    keyframes.push(Keyframe { t_us: start - 1, transform: before, ease: Ease::Smooth });
                    keyframes.push(Keyframe { t_us: start, transform: at(from), ease: Ease::Smooth });
                }
                Some(_) => {}
            }
            let (moves, last) = keys_from(from, start, &times, &positions, dead_zone);
            for (t_us, p) in moves {
                if keyframes.last().is_none_or(|k| k.t_us < t_us) {
                    keyframes.push(Keyframe { t_us, transform: at(p), ease: Ease::Smooth });
                }
            }
            held = Some((at(last), last));
        }
        let Some(first) = first else { continue };
        out.commands.push(update(&clip.id, first));
        out.commands.push(EditCmd::SetKeyframes { clip_id: clip.id.clone(), keyframes });
        if any_face { out.followed.push(clip.id.clone()) } else { out.centred.push(clip.id.clone()) }
    }
    Ok(out)
}

/// What one look at a clip found: the faces and the black bars around the picture.
struct Look {
    faces: Vec<Face>,
    bars: Option<Crop>,
}

/// A look at the clip `solo` at `u`, its picture drawn `size`, and that picture.
fn look_at(
    renderer: &mut Renderer,
    yunet: &mut Yunet,
    solo: &Project,
    (w, h): (u32, u32),
    u: i64,
    cancel: &AtomicBool,
) -> Result<(Look, Frame)> {
    let frame = Frame {
        width: w,
        height: h,
        rgba: renderer.render_until(solo, u, w, h, Wait::Exact, false, cancel).context("Rendering a clip")?,
    };
    let (fw, fh) = (w as f32, h as f32);
    let faces = yunet
        .detect(&frame, cancel)?
        .iter()
        .map(|d| Face {
            at: [(d.rect[0] + d.rect[2] / 2.0) / fw, (d.rect[1] + d.rect[3] / 2.0) / fh],
            area: d.rect[2] * d.rect[3] / (fw * fh),
            width: d.rect[2] / fw,
        })
        .collect();
    Ok((Look { faces, bars: bars(&frame) }, frame))
}

/// The clip `solo` at `t` as a small frame to find cuts in, drawn at the looks' `size`, as the decoder keeps its frames
/// at one size and seeks again for another.
fn small(renderer: &mut Renderer, solo: &Project, (w, h): (u32, u32), t: i64, cancel: &AtomicBool) -> Result<Vec<u8>> {
    check_cancel(cancel)?;
    let rgba = renderer.render_until(solo, t, w, h, Wait::Exact, false, cancel).context("Rendering a clip")?;
    Ok(Frame { width: w, height: h, rgba }.resized(THUMB.0, THUMB.1).rgba)
}

/// The size of the copies that are compared to find cuts, as a scene cut is found (`picture_difference`).
const THUMB: (u32, u32) = (64, 36);
/// How different two frames in a row must be at least to be a cut: below a hard cut between two shots, above what
/// motion changes from one frame to the next.
const CUT: f32 = 0.12;
/// How close the last time of the shot before a cut and the first of the shot after it are found: next to each
/// other, so no time an export draws falls between them.
const CUT_PRECISION_US: i64 = 1;

/// How far apart the small frames that find cuts are, in clip time: every frame of the file, as its decoder reads them
/// anyway between two looks half a second apart, or 30 between two looks further apart.
fn frame_step(asset: &Asset, every: i64) -> i64 {
    let frame = (1_000_000.0 / if asset.fps > 1.0 { asset.fps } else { 30.0 }) as i64;
    frame.max(every / 30).max(1)
}

/// The cuts in a run of small frames in time order, as the last frame of the shot before each and the first of the
/// shot after: two frames in a row that differ as much as a cut does and far more than the frames before them did,
/// so a camera move or a fade is none.
fn cuts(frames: &[&(i64, Vec<u8>)]) -> Vec<(i64, i64)> {
    let mut motion = 0.0f32;
    let mut out = Vec::new();
    for pair in frames.windows(2) {
        let change = picture_difference(&pair[0].1, &pair[1].1);
        if change >= CUT.max(motion * 3.0 + 0.02) {
            out.push((pair[0].0, pair[1].0));
        } else {
            motion = 0.8 * motion + 0.2 * change;
        }
    }
    out
}

/// The cut between the clip times `a`, still in the shot before it, and `b`, in the one after, narrowed to
/// `CUT_PRECISION_US` by halving the span towards the half that changes more.
fn narrow(mut a: i64, mut b: i64, draw: &mut dyn FnMut(i64) -> Result<Vec<u8>>) -> Result<(i64, i64)> {
    if b - a <= CUT_PRECISION_US {
        return Ok((a, b));
    }
    let (mut at_a, mut at_b) = (draw(a)?, draw(b)?);
    while b - a > CUT_PRECISION_US {
        let middle = a + (b - a) / 2;
        let at_middle = draw(middle)?;
        if picture_difference(&at_a, &at_middle) >= picture_difference(&at_middle, &at_b) {
            (b, at_b) = (middle, at_middle);
        } else {
            (a, at_a) = (middle, at_middle);
        }
    }
    Ok((a, b))
}

/// Darker than this, in luma from 0 to 1, a row or column of the picture is part of a black bar.
const BLACK: f32 = 0.1;

/// The widest bar over or under a picture, as a share of its height, and beside it, of its width: a film as wide as
/// 2.76:1 in 16:9, and a phone's 9:16 video in it.
const BARS: [f32; 2] = [0.2, 0.4];

/// The black bars of letterboxing or pillarboxing around a picture, as the crop that leaves them out, each side
/// with a little more so no dark edge stays; a bar under 1 % of the picture is none. None for a picture too dark to
/// tell, such as a fade through black or a title on black.
fn bars(frame: &Frame) -> Option<Crop> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let luma = frame.luma();
    let dark_row = |y: usize| luma[y * w..(y + 1) * w].iter().all(|&v| v < BLACK);
    let dark_column = |x: usize| (0..h).all(|y| luma[y * w + x] < BLACK);
    let share = |n: usize, of: usize| {
        let f = n as f32 / of as f32;
        if f < 0.01 { 0.0 } else { f + 0.005 }
    };
    let top = (0..h).take_while(|&y| dark_row(y)).count();
    let bottom = (0..h).rev().take_while(|&y| dark_row(y)).count();
    let left = (0..w).take_while(|&x| dark_column(x)).count();
    let right = (0..w).rev().take_while(|&x| dark_column(x)).count();
    let crop = Crop { left: share(left, w), top: share(top, h), right: share(right, w), bottom: share(bottom, h) };
    (crop.top.max(crop.bottom) <= BARS[0] && crop.left.max(crop.right) <= BARS[1]).then_some(crop)
}

/// The clip's crop, widened on each side to leave out the narrowest bar the shot's looks found there, so no part of
/// the picture any look shows is lost; the clip's own crop when widening it would leave hardly any picture. None when
/// neither crops anything.
fn without_bars(crop: Option<Crop>, bars: impl Iterator<Item = Crop>) -> Option<Crop> {
    let narrowest = bars.reduce(|a, b| Crop {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    });
    let (own, bars) = (crop.unwrap_or_default(), narrowest.unwrap_or_default());
    let widened = Crop {
        left: own.left.max(bars.left),
        top: own.top.max(bars.top),
        right: own.right.max(bars.right),
        bottom: own.bottom.max(bars.bottom),
    };
    if widened.left + widened.right > 0.9 || widened.top + widened.bottom > 0.9 {
        return crop;
    }
    (crop.is_some() || widened != Crop::default()).then_some(widened)
}

/// Where a face `widths` wide (the shot's faces, in fractions of the picture) goes across the canvas, and how far it may
/// move before the picture follows: across the middle of the safe area and `DEAD_ZONE`, unless the face's widest would
/// then reach past the frame's edge.
fn room_for(placement: &Placement, widths: impl Iterator<Item = f32>) -> ([f32; 2], [f32; 2]) {
    let widest = widths.fold(0.0f32, f32::max) * placement.size[0] / placement.canvas[0];
    let [x, y] = placement.aim;
    if widest >= 0.9 {
        return ([0.5, y], [0.02, DEAD_ZONE[1]]);
    }
    let x = x.clamp(widest / 2.0 + 0.02, 1.0 - widest / 2.0 - 0.02);
    let room = (x - widest / 2.0).min(1.0 - x - widest / 2.0);
    ([x, y], [DEAD_ZONE[0].min(room).max(0.02), DEAD_ZONE[1]])
}

fn within(a: [f32; 2], b: [f32; 2], dead_zone: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() <= dead_zone[0] && (a[1] - b[1]).abs() <= dead_zone[1]
}

/// The clip alone on a canvas of its picture's shape with the long side `side` pixels, as recorded: no framing,
/// animation or background.
pub(crate) fn solo(project: &Project, clip: &Clip, asset: &Asset, side: u32) -> (Project, (u32, u32)) {
    let k = side as f32 / asset.width.max(asset.height).max(1) as f32;
    let even = |v: u32| ((v as f32 * k).round() as u32).max(16) & !1;
    let size = (even(asset.width), even(asset.height));
    let mut solo = Project::new("reframe");
    solo.canvas = Canvas { width: size.0, height: size.1, background_blur: 0.0, ..project.canvas.clone() };
    solo.assets = vec![asset.clone()];
    let mut clip = Clip {
        start_us: 0,
        anim_in: None,
        anim_out: None,
        anim_loop: None,
        keyframes: Vec::new(),
        transition_in: None,
        ..clip.clone()
    };
    if let ClipContent::Media { transform, shape, background, eye_contact, chroma_key, .. } = &mut clip.content {
        *transform = Transform::default();
        *shape = None;
        *background = Background::None;
        *eye_contact = false;
        *chroma_key = Default::default();
    }
    solo.tracks[0].clips = vec![clip];
    (solo, size)
}

/// When the clip is looked at, from its start: every `every`, or once for a still image.
fn times(clip: &Clip, asset: &Asset, every: i64) -> Vec<i64> {
    let times: Vec<i64> = match asset.kind {
        AssetKind::Image => Vec::new(),
        _ => (0..).map(|i| every / 2 + i * every).take_while(|&u| u < clip.duration_us).collect(),
    };
    if times.is_empty() { vec![clip.duration_us / 2] } else { times }
}

/// Where a clip's picture can sit on a canvas.
pub(crate) struct Placement {
    canvas: [f32; 2],
    /// The picture's size on the canvas at `scale`, in pixels.
    size: [f32; 2],
    /// Left, top, right and bottom edge of the part the crop leaves, in fractions of the picture.
    visible: [f32; 4],
    pub(crate) scale: f32,
    /// Where the face goes, in fractions of the canvas.
    pub(crate) aim: [f32; 2],
}

impl Placement {
    /// On `canvas`, scaled so the visible part of the picture fills it, times the zoom it had beyond filling
    /// `before`.
    pub(crate) fn new(before: &Canvas, canvas: &Canvas, asset: &Asset, base: &Transform) -> Placement {
        Placement::cropped(before, canvas, asset, base, base.crop)
    }

    /// `new` with the picture cropped to `crop` instead of the clip's own crop, which the zoom is still measured by.
    fn cropped(before: &Canvas, canvas: &Canvas, asset: &Asset, base: &Transform, crop: Option<Crop>) -> Placement {
        let zoom = (base.scale / filling(before, asset, Crop::visible(base.crop))).max(1.0);
        let visible = Crop::visible(crop);
        let scale = filling(canvas, asset, visible) * zoom;
        Placement {
            canvas: [canvas.width as f32, canvas.height as f32],
            size: fitted(canvas, asset).map(|v| v * scale),
            visible,
            scale,
            aim: aim(canvas),
        }
    }

    /// The transform position that puts the point `at` of the picture on the point `on` of the canvas, both in
    /// fractions, or as near as it can while the picture covers the canvas.
    pub(crate) fn position(&self, at: [f32; 2], on: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| {
            let (low, high) = covering(self.canvas[i], self.size[i], self.visible[i], self.visible[i + 2]);
            // When the picture just fills the canvas, rounding can put `low` a hair above `high`.
            (on[i] - 0.5 - (at[i] - 0.5) * self.size[i] / self.canvas[i]).max(low).min(high)
        })
    }

    /// Whether the picture can move across or down by more than a pixel and still cover the canvas.
    pub(crate) fn has_room(&self) -> bool {
        [0, 1].into_iter().any(|i| {
            let (low, high) = covering(self.canvas[i], self.size[i], self.visible[i], self.visible[i + 2]);
            (high - low) * self.canvas[i] > 1.0
        })
    }

    /// The visible part of the picture in the middle of the canvas.
    fn centred(&self) -> [f32; 2] {
        let [left, top, right, bottom] = self.visible;
        self.position([(left + right) / 2.0, (top + bottom) / 2.0], [0.5, 0.5])
    }
}

/// The scale at which the `visible` part of the picture just covers the canvas.
fn filling(canvas: &Canvas, asset: &Asset, visible: [f32; 4]) -> f32 {
    let [w, h] = fitted(canvas, asset);
    let [left, top, right, bottom] = visible;
    (canvas.width as f32 / (w * (right - left)).max(1e-3)).max(canvas.height as f32 / (h * (bottom - top)).max(1e-3))
}

/// Where the face goes on the canvas, in fractions of it: across the middle of what Reels and TikTok leave free on
/// a vertical canvas, else of the canvas, and 40 % of the way down that, so the head keeps room above and stays
/// clear of captions, which sit below the middle.
fn aim(canvas: &Canvas) -> [f32; 2] {
    let (w, h) = (canvas.width as f32, canvas.height as f32);
    let (left, top, right, bottom) =
        canvas.safe_area().map_or((0.0, 0.0, w, h), |area| (area.left, area.top, area.right, area.bottom));
    [(left + right) / 2.0 / w, (top + 0.4 * (bottom - top)) / h]
}

/// The face to follow in each look: the largest, or one nearly as large near the one followed last, so another
/// face does not take over for a moment. None where no face was found.
fn follow(looks: &[Vec<Face>]) -> Vec<Option<Face>> {
    let mut last: Option<[f32; 2]> = None;
    looks
        .iter()
        .map(|faces| {
            let weight = |f: &Face| {
                let near = last.is_some_and(|l| (l[0] - f.at[0]).hypot(l[1] - f.at[1]) < 0.1);
                f.area * if near { 1.5 } else { 1.0 }
            };
            let face = *faces.iter().max_by(|a, b| weight(a).total_cmp(&weight(b)))?;
            last = Some(face.at);
            Some(face)
        })
        .collect()
}

/// The followed face in every look: where it was not found, where it was last (or first) seen, and each value the
/// median of five looks around it, so one wrong detection never moves the picture. None without any face.
pub(crate) fn smooth(track: &[Option<[f32; 2]>]) -> Option<Vec<[f32; 2]>> {
    let mut seen = *track.iter().flatten().next()?;
    let held: Vec<[f32; 2]> = track
        .iter()
        .map(|face| {
            seen = face.unwrap_or(seen);
            seen
        })
        .collect();
    Some(
        (0..held.len())
            .map(|i| {
                let window = &held[i.saturating_sub(2)..(i + 3).min(held.len())];
                [0, 1].map(|axis| {
                    let mut values: Vec<f32> = window.iter().map(|p| p[axis]).collect();
                    values.sort_by(f32::total_cmp);
                    values[values.len() / 2]
                })
            })
            .collect(),
    )
}

/// Keyframes, in clip time, that hold the picture while the face stays within `dead_zone` around where it was put
/// and move it on one smooth curve once it leaves: over `PAN_US` up to the look that found it gone, and on to the
/// last look of those that find it still going. None when it never moves.
pub(crate) fn keys(times: &[i64], positions: &[[f32; 2]], dead_zone: [f32; 2]) -> Vec<(i64, [f32; 2])> {
    keys_from(positions[0], 0, times, positions, dead_zone).0
}

/// `keys` for a picture held at `held` from `start` on, never moving before it, and where it is held after the
/// last look.
fn keys_from(
    mut held: [f32; 2],
    start: i64,
    times: &[i64],
    positions: &[[f32; 2]],
    dead_zone: [f32; 2],
) -> (Vec<(i64, [f32; 2])>, [f32; 2]) {
    let mut keys: Vec<(i64, [f32; 2])> = Vec::new();
    let mut previous = None;
    for (&t, &at) in times.iter().zip(positions) {
        if !within(at, held, dead_zone) {
            if keys.last().is_some_and(|k| Some(k.0) == previous) {
                // It went on since the last look: the same move goes on to here, instead of stopping on the way.
                keys.pop();
            } else {
                let from = (t - PAN_US).max(keys.last().map_or(start, |k| k.0));
                if keys.last().is_none_or(|k| k.0 < from) {
                    keys.push((from, held));
                }
            }
            keys.push((t, at));
            held = at;
        }
        previous = Some(t);
    }
    (keys, held)
}

pub(crate) fn update(clip_id: &str, transform: Transform) -> EditCmd {
    EditCmd::UpdateClip {
        clip_id: clip_id.into(),
        transform: Some(transform),
        volume: None,
        text: None,
        style: None,
        speed: None,
        keep_pitch: None,
        reverse: None,
        ramp: None,
        adjust: None,
        fade_in_us: None,
        fade_out_us: None,
        clean_voice: None,
        dereverb: None,
        normalize: None,
        leveler: None,
        shape: None,
        duck_db: None,
        mono: None,
        background: None,
        eye_contact: None,
        chroma_key: None,
        log: None,
        lut: None,
        shape_style: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(width: u32, height: u32) -> Canvas {
        Canvas { width, height, ..Project::new("reframe").canvas }
    }

    fn asset(width: u32, height: u32) -> Asset {
        Asset {
            id: "a".into(),
            name: "a.mp4".into(),
            path: "a.mp4".into(),
            kind: AssetKind::Video,
            duration_us: 10_000_000,
            width,
            height,
            fps: 30.0,
            has_audio: false,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    /// Where the point `at` of the picture lands on the canvas, in pixels, as the renderer places it.
    fn landing(p: &Placement, [x, y]: [f32; 2], at: [f32; 2]) -> [f32; 2] {
        let centre = [p.canvas[0] * (0.5 + x), p.canvas[1] * (0.5 + y)];
        [0, 1].map(|i| centre[i] + (at[i] - 0.5) * p.size[i])
    }

    #[test]
    fn a_wide_picture_fills_a_vertical_canvas_with_the_face_in_the_safe_area_and_never_shows_an_edge() {
        let (wide, tall) = (canvas(1920, 1080), canvas(1080, 1920));
        let p = Placement::new(&wide, &tall, &asset(1920, 1080), &Transform::default());
        assert!((p.scale - 1920.0 / 607.5).abs() < 1e-4, "{}", p.scale);
        // A face a third of the way across lands in the middle of what Reels leaves free, 480 px across.
        let at = p.position([1.0 / 3.0, 0.4], p.aim);
        assert!((landing(&p, at, [1.0 / 3.0, 0.4])[0] - 480.0).abs() < 0.5, "{at:?}");
        assert!(at[1].abs() < 1e-5, "the picture is exactly as tall as the canvas: {at:?}");
        // Without a face, the middle of the picture in the middle of the canvas; with a crop, the middle of what it leaves.
        assert_eq!(p.centred(), [0.0, 0.0]);
        let cropped = Transform { crop: Some(Crop { left: 0.5, ..Crop::default() }), ..Transform::default() };
        let half = Placement::new(&wide, &tall, &asset(1920, 1080), &cropped);
        assert!((landing(&half, half.centred(), [0.75, 0.5])[0] - 540.0).abs() < 0.5);
        // A face at the very edge: the picture stops at its own edge.
        let edge = p.position([0.02, 0.4], p.aim);
        assert!(landing(&p, edge, [0.0, 0.0])[0].abs() < 0.01, "{edge:?}");
        // A punch-in on the wide canvas stays a punch-in; doing it again changes nothing.
        let zoomed = Transform { scale: 1.2, ..Transform::default() };
        let p = Placement::new(&wide, &tall, &asset(1920, 1080), &zoomed);
        assert!((p.scale - 1.2 * 1920.0 / 607.5).abs() < 1e-3, "{}", p.scale);
        let again = Transform { scale: p.scale, ..Transform::default() };
        assert!((Placement::new(&tall, &tall, &asset(1920, 1080), &again).scale - p.scale).abs() < 1e-4);
        // A picture in picture does not fill the canvas, a full frame does.
        assert!(!layout::fills(&wide, &asset(1920, 1080), &Transform { scale: 0.45, x: 0.25, ..Transform::default() }));
        assert!(layout::fills(&wide, &asset(1920, 1080), &Transform::default()));
        assert!(!layout::fills(&tall, &asset(1920, 1080), &Transform::default()));
    }

    #[test]
    fn the_picture_holds_inside_the_dead_zone_and_one_wrong_face_never_moves_it() {
        let times: Vec<i64> = (0..12).map(|i| 250_000 + i * 500_000).collect();
        // A face wobbling a little, one false detection far off, then a move across.
        let mut track: Vec<Option<[f32; 2]>> = [0.33, 0.35, 0.31, 0.34, 0.9, 0.33, 0.32, 0.66, 0.67, 0.65, 0.66, 0.66]
            .into_iter()
            .map(|x| Some([x, 0.4]))
            .collect();
        track[2] = None;
        let smoothed = smooth(&track).unwrap();
        assert!(smoothed[..6].iter().all(|p| (p[0] - 0.33).abs() < 0.03), "{smoothed:?}");
        let positions: Vec<[f32; 2]> = smoothed.iter().map(|p| [0.5 - p[0], 0.0]).collect();
        let keys = keys(&times, &positions, DEAD_ZONE);
        // One move, from where it held to the new place, arriving with the look that saw the face gone.
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert_eq!(keys[1].0 - keys[0].0, PAN_US);
        assert!((keys[0].1[0] - positions[0][0]).abs() < 1e-6 && (keys[1].1[0] - (0.5 - 0.66)).abs() < 0.02);
        // Without any face nothing is followed; a still face never moves.
        assert!(smooth(&[None, None]).is_none());
        assert!(super::keys(&times[..3], &[[0.1, 0.0]; 3], DEAD_ZONE).is_empty());
        // A face that keeps going is followed in one move, not one that stops at every look.
        let walking = [[0.0, 0.0], [0.0, 0.0], [0.1, 0.0], [0.2, 0.0], [0.3, 0.0], [0.3, 0.0]];
        assert_eq!(
            super::keys(&times[..6], &walking, DEAD_ZONE),
            [(times[2] - PAN_US, [0.0, 0.0]), (times[4], [0.3, 0.0])]
        );
    }

    #[test]
    fn a_face_too_wide_for_the_safe_area_stays_whole_while_the_picture_holds() {
        let p = Placement::new(&canvas(1920, 1080), &canvas(1080, 1920), &asset(1920, 1080), &Transform::default());
        // A small face goes where it always did and may move as far as ever.
        assert_eq!(room_for(&p, [0.05].into_iter()), (p.aim, DEAD_ZONE));
        // A close-up as wide as a quarter of the wide picture spans 79 % of the vertical frame.
        let (aim, dead_zone) = room_for(&p, [0.1, 0.25].into_iter());
        let half = 0.25 * p.size[0] / p.canvas[0] / 2.0;
        assert!(aim[0] - half - dead_zone[0] >= 0.0 && aim[0] + half + dead_zone[0] <= 1.0, "{aim:?} {dead_zone:?}");
        assert_eq!(aim[1], p.aim[1]);
    }

    #[test]
    fn a_move_right_after_a_cut_starts_with_the_new_shot() {
        let (keys, held) = keys_from([0.0, 0.0], 4_000_000, &[4_250_000, 4_750_000], &[[0.3, 0.0]; 2], DEAD_ZONE);
        assert_eq!(keys, [(4_000_000, [0.0, 0.0]), (4_250_000, [0.3, 0.0])]);
        assert_eq!(held, [0.3, 0.0]);
    }

    /// A 64 × 36 picture of horizontal waves shifted `shift` pixels, in `level` grey.
    fn waves(shift: f32, level: f32) -> Vec<u8> {
        (0..36 * 64)
            .flat_map(|i| {
                let x = (i % 64) as f32 + shift;
                let v = (255.0 * (level + 0.3 * (x / 64.0 * std::f32::consts::TAU).sin())).clamp(0.0, 255.0) as u8;
                [v, v, v, 255]
            })
            .collect()
    }

    #[test]
    fn a_cut_is_found_to_the_microsecond_and_a_camera_move_or_a_fade_is_none() {
        // At 30 fps a frame lasts 33 333 µs; the 120th, at 4 s, starts the next shot.
        let frame = |u: i64| u * 30 / 1_000_000;
        let shots = |u: i64| if frame(u) < 120 { waves(frame(u) as f32, 0.3) } else { waves(20.0, 0.7) };
        // The small frames run from 3.5 s, 50 ms apart, so the cut falls between two of them.
        let run = |picture: &dyn Fn(i64) -> Vec<u8>| -> Vec<(i64, Vec<u8>)> {
            (0..20).map(|k| 3_500_000 + k * 50_000).map(|u| (u, picture(u))).collect()
        };
        let frames = run(&shots);
        let found = cuts(&frames.iter().collect::<Vec<_>>());
        assert_eq!(found, [(3_950_000, 4_000_000)]);
        let (last, first) = narrow(3_950_000, 4_000_000, &mut |u| Ok(shots(u))).unwrap();
        assert_eq!((last, first), (3_999_999, 4_000_000));
        // A camera move across a third of the picture in a second changes it as much as the cut, a frame at a time.
        let moving = |u: i64| waves(frame(u) as f32 * 0.7, 0.5);
        assert!(picture_difference(&moving(3_500_000), &moving(4_450_000)) >= CUT);
        assert!(cuts(&run(&moving).iter().collect::<Vec<_>>()).is_empty());
        // So does a fade from one shot to the other over the same second.
        let fading = |u: i64| {
            let k = ((u - 3_500_000) as f32 / 1_000_000.0).clamp(0.0, 1.0);
            let (a, b) = (waves(0.0, 0.3), waves(20.0, 0.7));
            a.iter().zip(&b).map(|(&a, &b)| (a as f32 + (b as f32 - a as f32) * k) as u8).collect()
        };
        assert!(cuts(&run(&fading).iter().collect::<Vec<_>>()).is_empty());
    }

    #[test]
    fn black_bars_are_left_out_but_never_more_than_any_look_shows_or_less_than_the_clip_crops() {
        // 200 × 100 with 12 black rows over and under a picture of waves.
        let mut rgba = Vec::new();
        for y in 0..100 {
            for x in 0..200 {
                let v = if (12..88).contains(&y) { 100 + (x % 50) as u8 } else { 4 };
                rgba.extend([v, v, v, 255]);
            }
        }
        let film = bars(&Frame { width: 200, height: 100, rgba }).unwrap();
        assert!((film.top - 0.125).abs() < 1e-4 && (film.bottom - 0.125).abs() < 1e-4, "{film:?}");
        assert_eq!((film.left, film.right), (0.0, 0.0));
        // A black frame, as in a fade through black, tells nothing, nor does a line of title on black.
        assert!(bars(&Frame { width: 200, height: 100, rgba: vec![0; 200 * 100 * 4] }).is_none());
        let title: Vec<u8> = (0..200 * 100)
            .flat_map(|i| {
                if (45..55).contains(&(i / 200)) && (40..160).contains(&(i % 200)) { [230; 4] } else { [0, 0, 0, 255] }
            })
            .collect();
        assert!(bars(&Frame { width: 200, height: 100, rgba: title }).is_none());

        let wider = Crop { top: 0.2, bottom: 0.2, ..Crop::default() };
        let own = Crop { left: 0.1, top: 0.05, ..Crop::default() };
        let crop = without_bars(Some(own), [film, wider].into_iter()).unwrap();
        assert_eq!(crop, Crop { left: 0.1, top: film.top, right: 0.0, bottom: film.bottom });
        assert_eq!(without_bars(None, std::iter::empty()), None);
        assert_eq!(without_bars(None, [Crop::default()].into_iter()), None);
        // A crop that keeps the right third, and a bar beside it, would leave no picture: the crop stays.
        let right = Crop { left: 0.7, ..Crop::default() };
        assert_eq!(without_bars(Some(right), [Crop { right: 0.34, ..Crop::default() }].into_iter()), Some(right));
    }

    /// A wide clip of `file` in tmp-test on a 16:9 project, reframed to 9:16, and the face models.
    fn reframed(file: &str, split_at: Option<i64>) -> (Project, Reframe, std::path::PathBuf) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test").join(file);
        let path = dunce::canonicalize(&path)
            .unwrap_or_else(|_| panic!("tmp-test/{file} is missing: run scripts/fixtures.sh"));
        let data = std::env::var_os("XDG_DATA_HOME").expect("run with scripts/isolated.sh");
        let models = std::path::PathBuf::from(data).join("nuzky/models");
        let mut project = Project::new("reframe");
        let asset = nuzky_engine::media::probe(&path, "wide".into()).unwrap();
        for cmd in [
            EditCmd::SetCanvas { width: 1920, height: 1080, background: None, background_blur: None, fps: None },
            EditCmd::AddAssets { assets: vec![asset] },
            EditCmd::AddClip { asset_id: "wide".into(), start_us: None, track_id: None },
        ] {
            project.apply(cmd).unwrap();
        }
        if let Some(at_us) = split_at {
            let first = project.tracks[0].clips[0].id.clone();
            project.apply(EditCmd::SplitClip { clip_id: first, at_us }).unwrap();
        }
        let reframed = reframe(&project, &models, (1080, 1920), None, &AtomicBool::new(false), &mut |_| {}).unwrap();
        for cmd in reframed.commands.clone() {
            project.apply(cmd).unwrap();
        }
        (project, reframed, models)
    }

    /// Where the largest face is in the reframed project at each time, as the renderer draws it at 540 × 960, after
    /// checking it is whole and centred inside what Reels leaves free.
    fn faces_whole_in_the_safe_area(project: &Project, models: &Path, times: impl Iterator<Item = i64>) {
        let (w, h) = (540, 960);
        let area = Canvas { width: w, height: h, ..project.canvas.clone() }.safe_area().unwrap();
        let mut renderer = Renderer::new().unwrap();
        let mut yunet = Yunet::load(models).unwrap();
        for t in times {
            let rgba = renderer.render(project, t, w, h, Wait::Exact, false).unwrap();
            let mut faces = yunet.detect(&Frame { width: w, height: h, rgba }, &AtomicBool::new(false)).unwrap();
            faces.sort_by(|a, b| (b.rect[2] * b.rect[3]).total_cmp(&(a.rect[2] * a.rect[3])));
            let [x, y, fw, fh] = faces.first().unwrap_or_else(|| panic!("no face at {t} µs")).rect;
            let centre = x + fw / 2.0;
            assert!(
                x >= 0.0 && x + fw <= w as f32 && y >= 0.0 && y + fh <= h as f32,
                "face cut at {t} µs: {:?}",
                [x, y, fw, fh]
            );
            assert!(area.left < centre && centre < area.right, "face outside the safe area at {t} µs: {centre}");
        }
    }

    /// The interview letterboxed as a film, her face a third of the way across, then after a hard cut at 4 s mirrored
    /// to two thirds (scripts/fixtures.sh). Reframed to 9:16 the picture fills the frame without the black bars and
    /// jumps with the cut, so her face, a close-up now, is whole and in the safe area at every tenth of a second, the
    /// frames on either side of the cut included.
    #[test]
    #[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
    fn a_letterboxed_film_with_a_cut_fills_a_vertical_frame_and_jumps_with_the_cut() {
        let (project, reframed, models) = reframed("wide-cut.mp4", None);
        assert_eq!((reframed.followed.len(), reframed.centred.len()), (1, 0));
        let clip = &project.tracks[0].clips[0];
        let keys: Vec<i64> = clip.keyframes.iter().map(|k| k.t_us).collect();
        let jump = keys.windows(2).find(|k| k[1] == k[0] + 1).unwrap_or_else(|| panic!("no jump at the cut: {keys:?}"));
        assert!((jump[1] - 4_000_000).abs() < 1_000, "{keys:?}");
        let crop = clip.keyframes[0].transform.crop.expect("the bars are cropped");
        assert!((crop.top - 138.0 / 1080.0).abs() < 0.01 && (crop.bottom - 138.0 / 1080.0).abs() < 0.01, "{crop:?}");

        faces_whole_in_the_safe_area(
            &project,
            &models,
            (0..80).map(|i| 50_000 + i * 100_000).chain([3_990_000, 4_000_000]),
        );
        // No row of black bar shows at the top or the bottom of the frame.
        let mut renderer = Renderer::new().unwrap();
        for t in [1_000_000, 6_000_000] {
            let rgba = renderer.render(&project, t, 270, 480, Wait::Exact, false).unwrap();
            let luma = Frame { width: 270, height: 480, rgba }.luma();
            for row in [0, 479] {
                let mean = luma[row * 270..(row + 1) * 270].iter().sum::<f32>() / 270.0;
                assert!(mean > BLACK, "row {row} at {t} µs is black: {mean}");
            }
        }
    }

    /// The interview filmed wide, her face crossing from a third to two thirds of the way at 5 s, cut at 7 s
    /// (scripts/fixtures.sh). Reframed to 9:16, the detector finds the face whole and centred inside what Reels leaves
    /// free in every quarter second of the result as the renderer draws it, and each clip moves at most once.
    #[test]
    #[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
    fn a_wide_talking_head_reframed_to_vertical_keeps_the_face_in_the_frame() {
        let (project, reframed, models) = reframed("wide-head.mp4", Some(7_000_000));
        assert_eq!((reframed.followed.len(), reframed.centred.len()), (2, 0));
        let moves: Vec<usize> = project.tracks[0].clips.iter().map(|c| c.keyframes.len() / 2).collect();
        assert!(moves.iter().all(|&m| m <= 1), "{moves:?}");
        faces_whole_in_the_safe_area(&project, &models, (0..40).map(|i| 125_000 + i * 250_000));
    }
}
