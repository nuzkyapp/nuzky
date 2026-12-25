//! Where new captions go: the usual place for the format unless it hides the speaker's eyes or mouth, text that is
//! already in the picture or anything put over it, such as a title, a graphic or an emoji, or lies half on the picture
//! and half on the bar beside it; then the nearest height that stays clear. All the captions share one place, as
//! captions that jump around are harder to read than ones slightly off.
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use nuzky_engine::{
    Project, Renderer, Wait,
    edit::{EditCmd, caption_layout},
    matte::without_backgrounds,
    model::{Clip, ClipContent, TextStyle, TrackKind},
    render::layer_bounds,
    text::TextRenderer,
};

use crate::covered::{Overlays, bbox, eyes_to_mouth, overlap, shifted};
use crate::frame::{Frame, Rect};
use crate::models;
use crate::nets::Yunet;
use crate::thumbnails::in_parallel;
use crate::timeline;

/// Captions looked at, spread over the video.
const LOOKS: usize = 16;
const LOOK_SIDE: u32 = 640;
/// Text in the picture stands still between two frames this far apart, while most of what is behind it moves.
const APART_US: i64 = 240_000;
/// Heights tried, as fractions of the canvas from its centre.
const STEP: f32 = 0.02;
const HIGHEST: f32 = -0.4;
/// Room kept around a face, as a share of the canvas height.
const GAP: f32 = 0.015;

/// What hiding something for the whole video costs beside moving the captions across the whole height.
const FACE: f32 = 12.0;
const TEXT: f32 = 6.0;
/// Half on the picture and half on the bar under it, a caption reads worse than whole on either.
const EDGE: f32 = 2.0;
/// A chin may stay under a caption, but one a little lower is better: less than a jump over the whole face costs.
const CHIN: f32 = 0.5;
/// Above the middle, captions are where nobody looks for them.
const ABOVE_MIDDLE: f32 = 0.35;

/// How much luma steps at the edge of a letter that is meant to be read.
const LETTER_EDGE: f32 = 0.3;
/// How little a pixel changes when it stands still.
const STILL: f32 = 0.05;
/// Edges along a row of letters, at least this many to a stretch as wide as three times the box is high.
const EDGES_IN_TEXT: usize = 10;

struct Look {
    captions: Vec<Rect>,
    hidden: Vec<(Rect, f32)>,
}

/// The height for the captions `edit` makes in `project`, as `Transform::y`; None when the usual one is the best or
/// there was nothing to look at within `budget`. Without the face model it still keeps off text.
pub fn caption_height(
    project: &Project,
    edit: &EditCmd,
    models_dir: &Path,
    budget: Duration,
    cancel: &AtomicBool,
) -> Result<Option<f32>> {
    let started = Instant::now();
    let mut captioned = project.clone();
    captioned.apply(edit.clone())?;
    let made: Vec<(&str, i64)> = captioned
        .tracks
        .iter()
        .filter(|t| t.is_speech_captions())
        .flat_map(|t| &t.clips)
        .map(|c| (c.id.as_str(), c.start_us + c.duration_us / 2))
        .collect();
    let shadow = captioned
        .tracks
        .iter()
        .filter(|t| t.is_speech_captions())
        .flat_map(|t| &t.clips)
        .find_map(|c| match &c.content {
            ClipContent::Text { style, transform, .. } => Some(shadow_room(style, transform.scale)),
            _ => None,
        })
        .unwrap_or(0.0);
    let every = made.len().div_ceil(LOOKS).max(1);
    let overlays = Overlays::of(&captioned, &mut TextRenderer::new());
    let speech = |clip: &Clip| made.iter().any(|(id, _)| *id == clip.id);
    // A title or an emoji can come and go between two of them.
    let during = |clip: &Clip| {
        let middle = clip.start_us + clip.duration_us / 2;
        let shows = made.iter().filter(|(_, t)| clip.start_us <= *t && *t < clip.end_us());
        shows.min_by_key(|(_, t)| (t - middle).abs()).copied()
    };
    let mut looks: Vec<(&str, i64)> = made.iter().skip(every / 2).step_by(every).copied().collect();
    for look in overlays.things().filter_map(during).take(LOOKS) {
        if !looks.contains(&look) {
            looks.push(look);
        }
    }
    let mut picture = without_backgrounds(project);
    picture.tracks.retain(|t| t.kind != TrackKind::Text);
    let size = timeline::size(&picture, LOOK_SIDE);
    let k = project.canvas.width as f32 / size.0 as f32;
    let faces = models::require(models::REFRAME, models_dir).is_ok();
    let seen = in_parallel(
        &looks,
        cancel,
        &mut |_| {},
        || {
            let yunet = if faces { Some(Yunet::load(models_dir)?) } else { None };
            Ok((Renderer::new().context("Starting frame renderer")?, yunet, TextRenderer::new()))
        },
        |(renderer, yunet, text), &(id, t), cancel| {
            if started.elapsed() > budget {
                return Ok(None);
            }
            let mut frame = |t: i64| -> Result<Frame> {
                let rgba = renderer.render(&picture, t, size.0, size.1, Wait::Exact, false)?;
                Ok(Frame { width: size.0, height: size.1, rgba })
            };
            let (now, before) = (frame(t)?, frame((t - APART_US).max(0))?);
            let mut hidden: Vec<(Rect, f32)> = Vec::new();
            if let Some(yunet) = yunet {
                for face in yunet.detect(&now, cancel)?.iter().map(|d| d.scaled(k)) {
                    hidden.extend([(eyes_to_mouth(&face), FACE), (face.rect, CHIN)]);
                }
                // Off its edge a caption goes further up the picture, where it could hide a mouth nobody looked for.
                hidden.extend(picture_edges(&picture, t, text).into_iter().map(|r| (r, EDGE)));
            }
            hidden.extend(text_in(&now, &before).into_iter().map(|r| (r.map(|v| v * k), TEXT)));
            let bounds = layer_bounds(&captioned, t, text);
            let captions =
                bounds.iter().filter(|(layer, ..)| layer == id).map(|(_, r, _)| within(bbox(r), shadow)).collect();
            let things = overlays.at(t, &bounds).into_iter().filter(|o| !speech(o.clip));
            hidden.extend(things.flat_map(|o| o.rects).map(|r| (r, TEXT)));
            Ok(Some(Look { captions, hidden }))
        },
    )?;
    let seen: Vec<Look> = seen.into_iter().flatten().collect();
    Ok(clearest(&seen, project))
}

/// The nearest place, as `Transform` x and y, that keeps every caption `edit` makes inside the title safe area; None when
/// the one it has does. Captions larger than the area are centred in it.
pub fn inside(project: &Project, edit: &EditCmd) -> Result<Option<[f32; 2]>> {
    let mut captioned = project.clone();
    captioned.apply(edit.clone())?;
    let safe = project.canvas.title_safe();
    let made = |start_us: i64| match edit {
        EditCmd::ReplaceCaptions { ranges: Some(ranges), .. } => {
            ranges.iter().any(|r| r.start_us <= start_us && start_us < r.end_us)
        }
        _ => true,
    };
    let speech = captioned.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    let mut clips: Vec<_> = speech.filter(|c| made(c.start_us)).collect();
    let Some(ClipContent::Text { transform, style, .. }) = clips.first().map(|c| &c.content) else { return Ok(None) };
    let (transform, shadow) = (transform.clone(), shadow_room(style, transform.scale));
    clips.sort_by_key(|c| match &c.content {
        ClipContent::Text { text, .. } => std::cmp::Reverse(text.chars().count()),
        _ => std::cmp::Reverse(0),
    });
    let mut text = TextRenderer::new();
    let [mut left, mut top, mut right, mut bottom] = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for clip in clips.iter().take(LONGEST) {
        let bounds = layer_bounds(&captioned, clip.start_us + clip.duration_us / 2, &mut text);
        let Some((_, shown, _)) = bounds.iter().find(|(id, ..)| *id == clip.id) else { continue };
        let [x, y, w, h] = within(bbox(shown), shadow);
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + w), bottom.max(y + h));
    }
    let shift = |low: f32, high: f32, from: f32, to: f32| {
        if high - low > to - from {
            (from + to - low - high) / 2.0
        } else {
            (from - low).max(0.0) + (to - high).min(0.0)
        }
    };
    let (dx, dy) = (shift(left, right, safe.left, safe.right), shift(top, bottom, safe.top, safe.bottom));
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    Ok((left <= right && dx.abs().max(dy.abs()) >= 1.0).then_some([transform.x + dx / w, transform.y + dy / h]))
}

/// How far the shadow of a text drawn `scale` times as large reaches past it, which its layer makes room for on every
/// side and which may fall outside a safe area.
fn shadow_room(style: &TextStyle, scale: f32) -> f32 {
    style.shadow.as_ref().map_or(0.0, |shadow| {
        let ((dx, dy), blur) = shadow.in_pixels(style.font_size);
        (dx.abs().max(dy.abs()) + blur) * scale
    })
}

fn within([x, y, w, h]: Rect, room: f32) -> Rect {
    [x + room, y + room, w - 2.0 * room, h - 2.0 * room]
}

/// Captions measured to find how far all of them reach.
const LONGEST: usize = 40;

fn clearest(looks: &[Look], project: &Project) -> Option<f32> {
    let height = project.canvas.height as f32;
    let safe = project.canvas.title_safe();
    let usual = caption_layout(&project.canvas).y;
    if looks.is_empty() {
        return None;
    }
    let cost = |y: f32| {
        let by = [0.0, (y - usual) * height];
        let boxes = || looks.iter().flat_map(|l| l.captions.iter().map(move |c| (l, shifted(*c, by))));
        if y != usual && boxes().any(|(_, r)| r[1] < safe.top || r[1] + r[3] > safe.bottom) {
            return f32::INFINITY;
        }
        let gap = GAP * height;
        let hidden: f32 = boxes()
            .map(|(look, r)| {
                look.hidden
                    .iter()
                    .filter(|(o, _)| overlap(r, [o[0], o[1] - gap, o[2], o[3] + 2.0 * gap]))
                    .map(|(_, cost)| *cost)
                    .fold(0.0, f32::max)
            })
            .sum();
        hidden / looks.len() as f32 + (y - usual).abs() + if y < 0.0 { ABOVE_MIDDLE } else { 0.0 }
    };
    let steps = ((0.5 - HIGHEST) / STEP) as i32;
    let best = (0..=steps)
        .map(|i| HIGHEST + i as f32 * STEP)
        .chain([usual])
        .map(|y| (cost(y), y))
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    (cost(usual) - best.0 > 0.05).then_some(best.1)
}

/// The upper and lower edges at `t` where a picture meets the plain background of the canvas, as a wide video has them on
/// a vertical one. An edge over another layer, such as one of a split screen, is none, and neither is one over the blurred
/// copy that fills the canvas.
fn picture_edges(picture: &Project, t: i64, text: &mut TextRenderer) -> Vec<Rect> {
    if picture.canvas.background_blur > 0.0 {
        return Vec::new();
    }
    let height = picture.canvas.height as f32;
    let media = |id: &str| {
        let clips = picture.tracks.iter().flat_map(|t| &t.clips);
        clips.filter(|c| c.id == id).any(|c| matches!(c.content, ClipContent::Media { .. }))
    };
    let layers: Vec<(bool, Rect)> = layer_bounds(picture, t, text)
        .iter()
        .filter(|(_, [a, b, ..], _)| (a[0] - b[0]).abs().min((a[1] - b[1]).abs()) < 1.0)
        .map(|(id, shown, _)| (media(id), bbox(shown)))
        .collect();
    let covered = |x: f32, w: f32, y: f32| {
        layers.iter().any(|(_, r)| r[0] <= x + 1.0 && x + w <= r[0] + r[2] + 1.0 && r[1] <= y && y <= r[1] + r[3])
    };
    let pictures = layers.iter().filter(|(media, _)| *media);
    pictures
        .flat_map(|&(_, [x, y, w, h])| [(x, w, y, y - EDGE_BESIDE), (x, w, y + h, y + h + EDGE_BESIDE)])
        .filter(|&(x, w, _, beside)| 0.0 < beside && beside < height && !covered(x, w, beside))
        .map(|(x, w, y, _)| [x, y, w, 0.0])
        .collect()
}

/// How far beside an edge, in canvas pixels, the background shows; a thinner bar is not seen.
const EDGE_BESIDE: f32 = 4.0;

/// Lines of text burnt into the picture: rows of strong edges, close together, that stand still between `now` and
/// `before`. A picture that stands still as a whole says nothing about which of its edges are letters, so there only
/// rows much busier than the rest count.
fn text_in(now: &Frame, before: &Frame) -> Vec<Rect> {
    let (w, h) = (now.width as usize, now.height as usize);
    let (a, b) = (now.luma(), before.luma());
    let still = a.iter().zip(&b).filter(|(a, b)| (*a - *b).abs() < STILL).count() as f32 / a.len().max(1) as f32;
    let line = (h / 48).max(6);
    let span = (line * 6).min(w);
    let mut found: Vec<Rect> = Vec::new();
    for top in (0..h.saturating_sub(line)).step_by(line / 2) {
        let mut left: Option<usize> = None;
        let mut right = 0;
        for x0 in (0..=w - span).step_by(span / 3) {
            let rows =
                (top..top + line).filter(|&y| letters(&a[y * w + x0..][..span], &b[y * w + x0..][..span])).count();
            let needed = if still > 0.9 { line * 3 / 4 } else { line / 2 };
            if rows >= needed {
                left.get_or_insert(x0);
                right = x0 + span;
            }
        }
        if let Some(left) = left {
            found.push([left as f32, top as f32, (right - left) as f32, line as f32]);
        }
    }
    if still > 0.9 && found.len() > h / line / 2 { Vec::new() } else { found }
}

/// Whether a stretch of a row alternates between light and dark as letters do, in both frames alike.
fn letters(now: &[f32], before: &[f32]) -> bool {
    let mut edges = 0;
    let mut up = None;
    for x in 2..now.len() {
        let step = now[x] - now[x - 2];
        let held = (now[x] - before[x]).abs() < STILL && (now[x - 2] - before[x - 2]).abs() < STILL;
        if held && step.abs() > LETTER_EDGE && up != Some(step > 0.0) {
            up = Some(step > 0.0);
            edges += 1;
        }
    }
    edges >= EDGES_IN_TEXT
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::model::Canvas;

    fn wide() -> Project {
        let mut project = Project::new("place");
        project.canvas = Canvas { width: 1920, height: 1080, ..project.canvas };
        project
    }

    fn look(caption: Rect, hidden: &[(Rect, f32)]) -> Look {
        Look { captions: vec![caption], hidden: hidden.to_vec() }
    }

    #[test]
    fn captions_leave_the_usual_place_only_for_a_face_or_text_there() {
        let project = wide();
        let usual = [600.0, 857.0, 720.0, 100.0];
        assert_eq!(clearest(&[look(usual, &[])], &project), None);
        let face = [800.0, 200.0, 300.0, 300.0];
        assert_eq!(clearest(&[look(usual, &[(face, FACE)])], &project), None);
        let chin = [700.0, 300.0, 500.0, 580.0];
        let lower = clearest(&[look(usual, &[(face, FACE), (chin, CHIN)])], &project).unwrap();
        assert!(lower > caption_layout(&project.canvas).y, "just under the chin: {lower}");
        let whole_face = [0.0, 100.0, 1920.0, 940.0];
        assert_eq!(clearest(&[look(usual, &[(whole_face, CHIN)])], &project), None, "no jump to the top");
        let lower_third = [200.0, 880.0, 900.0, 90.0];
        let y = clearest(&[look(usual, &[(lower_third, TEXT), (face, FACE)])], &project).unwrap();
        let moved = shifted(usual, [0.0, (y - caption_layout(&project.canvas).y) * 1080.0]);
        assert!(!overlap(moved, lower_third) && !overlap(moved, face), "{y}");
        assert!(y > 0.0, "still under the middle: {y}");
    }

    #[test]
    fn captions_of_a_wide_video_on_a_vertical_canvas_leave_the_edge_of_its_picture() {
        let mut project = Project::new("edge");
        let asset = serde_json::json!({"id": "talk", "name": "talk", "path": "/tmp/talk.mp4", "kind": "video",
            "durationUs": 5_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": true});
        for edit in [
            serde_json::json!({"type": "addAssets", "assets": [asset]}),
            serde_json::json!({"type": "addClip", "assetId": "talk"}),
        ] {
            project.apply(serde_json::from_value(edit).unwrap()).unwrap();
        }
        let edges = |project: &Project| picture_edges(project, 1_000_000, &mut TextRenderer::new());
        let [top, bottom] = edges(&project)[..] else { panic!("{:?}", edges(&project)) };
        assert!((top[1] - 656.25).abs() < 1.0 && (bottom[1] - 1263.75).abs() < 1.0, "{top:?} {bottom:?}");
        let with = |height: f32, hidden: &[(Rect, f32)]| {
            let usual = [200.0, 1248.0 - height / 2.0, 680.0, height];
            let y = clearest(&[look(usual, hidden)], &project).unwrap();
            shifted(usual, [0.0, (y - caption_layout(&project.canvas).y) * 1920.0])
        };
        let on_picture = with(230.0, &[(bottom, EDGE)]);
        assert!(on_picture[1] > top[1] && on_picture[1] + on_picture[3] < bottom[1], "{on_picture:?}");
        let mouth = [400.0, 800.0, 300.0, 400.0];
        let on_bar = with(90.0, &[(bottom, EDGE), (mouth, FACE)]);
        assert!(on_bar[1] > bottom[1], "under the picture when the face fills it and there is room: {on_bar:?}");
        project.canvas.background_blur = 0.5;
        assert!(edges(&project).is_empty());
    }

    #[test]
    fn letters_that_stand_still_are_text_and_moving_grass_is_not() {
        let frame = |letters: bool, shift: usize| {
            let (w, h) = (320, 180);
            let mut rgba = vec![255; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let grass = if (x * 7 + y * 13 + shift * 5) % 11 < 5 { 40 } else { 160 };
                    let on_text = letters && (120..132).contains(&y) && (60..260).contains(&x);
                    let v = if on_text { if x / 3 % 2 == 0 { 250 } else { 10 } } else { grass };
                    rgba[(y * w + x) * 4..][..3].fill(v);
                }
            }
            Frame { width: w as u32, height: h as u32, rgba }
        };
        assert!(text_in(&frame(false, 0), &frame(false, 1)).is_empty());
        let found = text_in(&frame(true, 0), &frame(true, 1));
        assert!(!found.is_empty() && found.iter().all(|r| r[1] >= 108.0 && r[1] <= 138.0), "{found:?}");
    }
}
