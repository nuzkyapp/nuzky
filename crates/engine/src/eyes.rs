//! Eye contact, experimental: a speaker who reads a script from a screen beside the lens gets their eyes turned back
//! to the lens. Eyes that look into the lens have their irises, taken together, in the middle of their eyes, but for
//! a little that comes with the turn of the head, so where the lens is follows from the face alone and nothing about
//! the take has to be known. Each iris slides along its eye under lids that stay put, both eyes by the same angle.
//! Only the sideways part is corrected: looking down also lowers the lids, and opening them again looks worse than
//! leaving them. Research and measurements: docs/research/2026-12-14-eye-contact.md.
//!
//! The eyes are measured once per file in the background and kept per file like person mattes (`crate::matte`), in
//! the same 2 s chunks of source time. Each chunk is measured from its own stretch of the file with half a second
//! more on each side, so it comes out the same whichever chunks were measured with it. Measuring needs a face model,
//! which this crate does not run: the caller passes one in (`nuzky_vision::eyes`). The renderer moves the pixels of
//! the decoded frame before anything else draws it, so the preview, export, effects and HDR all show the same eyes.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};

use crate::audio::lock_cache;
use crate::gpu::{Texels, texture_uv};
use crate::matte::{CHUNK_US, WHOLE_CLIP, chunk_of, remove_others, runs_of, shown_chunks, unmade, upright_pixels};
use crate::media::{RgbaFrame, VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, ClipContent, Project};
use crate::retime::NEAR_US;

/// Raised whenever the eyes are measured differently, so measurements made before are made again.
pub const EYES_VERSION: &str = "e2";
/// Measured on each side of a chunk, so its filters see the same frames whichever chunks ran with it.
const CONTEXT_US: i64 = 700_000;
/// The longer side of the picture the face model looks at: the eyes of a 4K take keep their detail.
const ANALYSIS_LONG_SIDE: u32 = 1920;
const MAGIC: &[u8; 4] = b"NZE2";
/// Most frames a chunk can hold: 2 s at 240 fps, with room for odd timestamps.
const MAX_FRAMES: usize = 1024;
/// Chunks a renderer keeps read.
const KEPT_CHUNKS: usize = 8;
/// The share of the distance from the lens that remains, so reading still moves the eyes.
const KEEP: f32 = 0.1;
/// Degrees both eyes together look aside of their middles for each degree the head turns while they look into the
/// lens: the eyeballs turn about a point some 2-4 mm behind the corners of the eyes.
const LENS_PER_YAW: f32 = 0.3;
/// The share of the eyes' look aside that Face Mesh sees: it pulls irises towards the middle of their eyes.
const SEEN: f32 = 0.8;
/// Degrees from the lens over which the correction fades out: further is a look aside the speaker meant.
const FADE_DEG: (f32, f32) = (22.0, 30.0);
/// Degrees the head turns away from the lens over which the correction fades out.
const YAW_DEG: (f32, f32) = (22.0, 32.0);
/// Time from the nearest frame with a trusted gaze over which the correction fades out: a blink keeps it, so the eyes
/// do not swing to the text and back around it.
const BRIDGE_US: (f32, f32) = (150_000.0, 300_000.0);
/// Frames on each side that a steady gaze is averaged over, and the degrees apart at which one stops counting.
const STEADY: (usize, f32) = (5, 2.0);
/// How far the filtered eye may lie from the measured one, in widths of the eye, before the measured one is used.
const LAG: f32 = 0.04;
/// The iris's diameter over the eyeball's radius, 11.7 mm over 12 mm: an iris moved by `d` diameters turns the eye
/// by `asin(IRIS_OVER_RADIUS * d)`.
const IRIS_OVER_RADIUS: f32 = 0.97;
/// How far inside the lids a moved pixel is taken from, so no lash is pulled into the eye.
const LID_MARGIN: f32 = 0.75;
/// Frames on each side of one that its measurements are filtered over.
const FILTER: usize = 2;

/// Face Mesh landmarks of one eye: its corners from the left of the picture to the right, the iris's centre and
/// ring, and the lids from corner to corner.
struct Landmarks {
    corners: [usize; 2],
    iris: usize,
    ring: [usize; 4],
    upper: [usize; 9],
    lower: [usize; 9],
}

/// The person's right eye, on the left of the picture, then their left eye.
const EYE_LANDMARKS: [Landmarks; 2] = [
    Landmarks {
        corners: [33, 133],
        iris: 468,
        ring: [469, 470, 471, 472],
        upper: [33, 246, 161, 160, 159, 158, 157, 173, 133],
        lower: [33, 7, 163, 144, 145, 153, 154, 155, 133],
    },
    Landmarks {
        corners: [362, 263],
        iris: 473,
        ring: [474, 475, 476, 477],
        upper: [362, 398, 384, 385, 386, 387, 388, 466, 263],
        lower: [362, 382, 381, 380, 374, 373, 390, 249, 263],
    },
];
/// Face Mesh landmarks the head's turn is read from: the cheeks, the forehead and the chin.
const CHEEKS: [usize; 2] = [234, 454];
const FOREHEAD: usize = 10;
const CHIN: usize = 152;

/// One eye as measured, in the upright picture with its width as 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    /// Its corners, the one on the left of the picture first.
    pub corners: [[f32; 2]; 2],
    /// The iris's centre from the middle of the corners, along them, in iris diameters.
    pub offset: f32,
    /// The same across them, towards the chin.
    pub across: f32,
    pub radius: f32,
    /// The lids as `t = a s² + b s + c`: `s` along the corners from their middle and `t` across towards the chin,
    /// both in halves of the corners' distance.
    pub upper: [f32; 3],
    pub lower: [f32; 3],
}

/// The eyes of one frame, filtered over the frames around it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeFrame {
    /// The person's right eye, then their left.
    pub eyes: [Eye; 2],
    /// How far both eyes turn to look into the lens, in degrees to the right of the picture.
    pub turn: f32,
}

const FLOATS: usize = 2 * 13 + 1;

impl EyeFrame {
    fn to_floats(self) -> [f32; FLOATS] {
        let mut out = [0.0; FLOATS];
        for (e, eye) in self.eyes.iter().enumerate() {
            let o = &mut out[e * 13..][..13];
            o[..4].copy_from_slice(&[eye.corners[0][0], eye.corners[0][1], eye.corners[1][0], eye.corners[1][1]]);
            o[4..7].copy_from_slice(&[eye.offset, eye.across, eye.radius]);
            o[7..10].copy_from_slice(&eye.upper);
            o[10..13].copy_from_slice(&eye.lower);
        }
        out[26] = self.turn;
        out
    }

    fn from_floats(f: &[f32]) -> EyeFrame {
        let eye = |o: &[f32]| Eye {
            corners: [[o[0], o[1]], [o[2], o[3]]],
            offset: o[4],
            across: o[5],
            radius: o[6],
            upper: [o[7], o[8], o[9]],
            lower: [o[10], o[11], o[12]],
        };
        EyeFrame { eyes: [eye(&f[..13]), eye(&f[13..26])], turn: f[26] }
    }
}

fn chunk_path(dir: &Path, key: &str, chunk: i64) -> PathBuf {
    dir.join("eyes").join(format!("{key}.{chunk}.{EYES_VERSION}.bin"))
}

/// Each video file a drawn clip with eye contact shows, with the chunks of it that clips show.
pub fn needed(project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    shown_chunks(project, |clip, asset| {
        let shown =
            asset.kind == AssetKind::Video && matches!(clip.content, ClipContent::Media { eye_contact: true, .. });
        if shown { WHOLE_CLIP.to_vec() } else { Vec::new() }
    })
}

/// What `needed` asks for that is not measured yet.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    unmade(needed(project), |_, key, c| chunk_path(cache_dir, key, c))
}

/// The face model: an upright RGBA frame with its width and height in, the 478 Face Mesh landmarks of its face in
/// its pixels out (x, y and depth on the scale of x), or `None` when it shows no face.
pub type Measure<'a> = dyn FnMut(&[u8], (u32, u32)) -> Result<Option<Vec<[f32; 3]>>> + 'a;

/// One frame as the model saw it, before filtering.
#[derive(Clone, Copy, Debug)]
struct Raw {
    eyes: [Eye; 2],
    yaw: f32,
}

/// Measures the `chunks` of `asset`'s eyes that are not measured yet, from the file itself. Other callers for the same
/// file wait for this one. An error from `progress` stops it and leaves no unfinished chunk.
pub fn prepare(
    cache_dir: &Path,
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    measure: &mut Measure,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let _lock = lock_cache(&cache_dir.join("eyes").join(&key), &mut |p| progress(p))?;
    let todo: Vec<i64> = chunks.iter().copied().filter(|&c| !chunk_path(cache_dir, &key, c).exists()).collect();
    if todo.is_empty() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    let runs = runs_of(todo);
    let fps = if asset.fps > 0.0 { asset.fps.min(240.0) } else { 30.0 };
    let total =
        runs.iter().map(|(a, b)| ((b - a + 1) * CHUNK_US + 2 * CONTEXT_US) as f64 / 1e6 * fps).sum::<f64>().max(1.0);
    let (w, h) = decoder.source_size();
    let scale = (ANALYSIS_LONG_SIDE as f32 / w.max(h).max(1) as f32).min(1.0);
    let size = ((w as f32 * scale).round().max(2.0) as u32, (h as f32 * scale).round().max(2.0) as u32);
    let (upright, shown) = upright_pixels(size, asset);
    let mut done = 0.0;
    for (first, last) in runs {
        let (start, end) = (first * CHUNK_US - CONTEXT_US, (last + 1) * CHUNK_US + CONTEXT_US);
        decoder.seek(start.max(0))?;
        let mut frames: Vec<(i64, Option<Raw>)> = Vec::new();
        let mut next = first;
        while let Some((t, frame)) = decoder.next_frame()? {
            if t >= end {
                break;
            }
            if t < start {
                continue;
            }
            let rgba = decoder.convert(&frame, t, size.0, size.1)?;
            let pixels = rgba.data.as_chunks::<4>().0;
            let picture: Vec<u8> = shown.iter().flat_map(|&i| pixels[i]).collect();
            let raw = measure(&picture, upright)?.and_then(|points| raw_eyes(&points, upright.0 as f32));
            // A later frame at the same time is the one shown.
            match frames.last_mut() {
                Some(last) if last.0 == t => *last = (t, raw),
                _ => frames.push((t, raw)),
            }
            // A chunk is written once the frames after it are in, so a job stopped later keeps it.
            while next <= last && t >= (next + 1) * CHUNK_US + CONTEXT_US {
                write_measured(cache_dir, &key, next, &frames)?;
                next += 1;
                frames.retain(|(f, _)| *f >= next * CHUNK_US - CONTEXT_US);
            }
            done += 1.0;
            progress((done / total).min(1.0) as f32)?;
        }
        for c in next..=last {
            write_measured(cache_dir, &key, c, &frames)?;
        }
    }
    Ok(())
}

/// Writes chunk `c` from the measured `frames` around it.
fn write_measured(cache_dir: &Path, key: &str, c: i64, frames: &[(i64, Option<Raw>)]) -> Result<()> {
    let (from, to) = (c * CHUNK_US, (c + 1) * CHUNK_US);
    let window: Vec<(i64, Option<Raw>)> =
        frames.iter().filter(|(t, _)| *t >= from - CONTEXT_US && *t < to + CONTEXT_US).copied().collect();
    // The chunk's own frames, after the one shown at its start.
    let own = window.partition_point(|(t, _)| *t < from).saturating_sub(1)..window.partition_point(|(t, _)| *t < to);
    write_chunk(&chunk_path(cache_dir, key, c), &filtered(&window, own))
}

fn write_chunk(path: &Path, frames: &[(i64, EyeFrame)]) -> Result<()> {
    anyhow::ensure!(frames.len() <= MAX_FRAMES, "Too many frames in 2 s: {}", frames.len());
    let mut bytes = Vec::from(&MAGIC[..]);
    bytes.extend((frames.len() as u32).to_le_bytes());
    for (t, frame) in frames {
        bytes.extend(t.to_le_bytes());
        for v in frame.to_floats() {
            bytes.extend(v.to_le_bytes());
        }
    }
    crate::replace::write_whole(path, &bytes).context("CACHE_UNAVAILABLE: writing the measured eyes")?;
    remove_others(path);
    Ok(())
}

/// A chunk as read back; a damaged file reads as missing and is removed, so it is measured again.
fn read_chunk(path: &Path) -> Option<Vec<(i64, EyeFrame)>> {
    let bytes = std::fs::read(path).ok()?;
    let frames = parsed(&bytes);
    if frames.is_none() {
        std::fs::remove_file(path).ok();
    }
    frames
}

fn parsed(bytes: &[u8]) -> Option<Vec<(i64, EyeFrame)>> {
    if bytes.get(..4)? != MAGIC {
        return None;
    }
    let count = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let stride = 8 + FLOATS * 4;
    if count > MAX_FRAMES || bytes.len() != 8 + count * stride {
        return None;
    }
    let frames = bytes[8..]
        .chunks_exact(stride)
        .map(|record| {
            let t = i64::from_le_bytes(record[..8].try_into().unwrap());
            let floats: Vec<f32> = record[8..].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            (t, EyeFrame::from_floats(&floats))
        })
        .collect::<Vec<_>>();
    frames.iter().all(|(_, f)| f.to_floats().iter().all(|v| v.is_finite())).then_some(frames)
}

/// The eyes and the head's turn from the landmarks of one frame, with the picture `width` wide.
fn raw_eyes(points: &[[f32; 3]], width: f32) -> Option<Raw> {
    if points.len() < 478 || width <= 0.0 {
        return None;
    }
    let at = |i: usize| [points[i][0] / width, points[i][1] / width];
    let mut eyes = [Eye::default(); 2];
    for (eye, marks) in eyes.iter_mut().zip(&EYE_LANDMARKS) {
        let (a, b) = (at(marks.corners[0]), at(marks.corners[1]));
        let half = distance(a, b) / 2.0;
        if half <= 0.0 {
            return None;
        }
        let axis = [(b[0] - a[0]) / (2.0 * half), (b[1] - a[1]) / (2.0 * half)];
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let local = |p: [f32; 2]| {
            let q = [p[0] - mid[0], p[1] - mid[1]];
            [(q[0] * axis[0] + q[1] * axis[1]) / half, (-q[0] * axis[1] + q[1] * axis[0]) / half]
        };
        let centre = at(marks.iris);
        let radius = marks.ring.iter().map(|&i| distance(at(i), centre)).sum::<f32>() / 4.0;
        if radius <= 0.0 {
            return None;
        }
        let iris = local(centre);
        *eye = Eye {
            corners: [a, b],
            offset: iris[0] * half / (2.0 * radius),
            across: iris[1] * half / (2.0 * radius),
            radius,
            upper: quadratic(&marks.upper.map(|i| local(at(i))))?,
            lower: quadratic(&marks.lower.map(|i| local(at(i))))?,
        };
    }
    // The face's normal from its width and height in depth: its sideways part is the head's turn.
    let sub =
        |a: usize, b: usize| [points[a][0] - points[b][0], points[a][1] - points[b][1], points[a][2] - points[b][2]];
    let (x, y) = (sub(CHEEKS[1], CHEEKS[0]), sub(CHIN, FOREHEAD));
    let n = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length <= 0.0 {
        return None;
    }
    Some(Raw { eyes, yaw: (n[0] / length).clamp(-1.0, 1.0).asin().to_degrees() })
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The least-squares `t = a s² + b s + c` through `points` (`[s, t]`).
fn quadratic(points: &[[f32; 2]]) -> Option<[f32; 3]> {
    let mut m = [[0f64; 4]; 3];
    for &[s, t] in points {
        let (s, t) = (s as f64, t as f64);
        let row = [s * s, s, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            m[i][3] += row[i] * t;
        }
    }
    for col in 0..3 {
        let pivot = (col..3).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        m.swap(col, pivot);
        if m[col][col].abs() < 1e-12 {
            return None;
        }
        let pivot = m[col];
        for (row, values) in m.iter_mut().enumerate() {
            if row != col {
                let k = values[col] / pivot[col];
                for (value, p) in values.iter_mut().zip(pivot).skip(col) {
                    *value -= k * p;
                }
            }
        }
    }
    Some([0, 1, 2].map(|i| (m[i][3] / m[i][i]) as f32))
}

fn poly(c: [f32; 3], s: f32) -> f32 {
    (c[0] * s + c[1]) * s + c[2]
}

/// 0 at `edges.0` or before, 1 at `edges.1` or after, smooth between.
fn smoothstep(edges: (f32, f32), x: f32) -> f32 {
    let t = ((x - edges.0) / (edges.1 - edges.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// How far an eye looks along its corners, in degrees, from its iris's offset.
fn degrees(offset: f32) -> f32 {
    (IRIS_OVER_RADIUS * offset).clamp(-1.0, 1.0).asin().to_degrees()
}

/// How open an eye is: the lids' distance in its middle, in halves of the corners' distance.
fn opening(eye: &Eye) -> f32 {
    eye.lower[2] - eye.upper[2]
}

/// How far both eyes look aside of the lens, in degrees.
fn aside(raw: &Raw, yaw: f32) -> f32 {
    ((degrees(raw.eyes[0].offset) + degrees(raw.eyes[1].offset)) / 2.0 - LENS_PER_YAW * yaw) / SEEN
}

/// Whether each frame of `window` shows where the eyes look: not while an eye is closing, an iris has the wrong size
/// or lies outside its lids, or the eyes disagree, nor right beside such a frame.
fn trusted(window: &[(i64, Option<Raw>)]) -> Vec<bool> {
    let present: Vec<&Raw> = window.iter().filter_map(|(_, r)| r.as_ref()).collect();
    let typical = |f: &dyn Fn(&Raw) -> f32| median(&mut present.iter().map(|r| f(r)).collect::<Vec<_>>());
    let open = [0, 1].map(|e| typical(&|r: &Raw| opening(&r.eyes[e])));
    let radius = [0, 1].map(|e| typical(&|r: &Raw| r.eyes[e].radius));
    let apart = typical(&|r: &Raw| degrees(r.eyes[0].offset) - degrees(r.eyes[1].offset));
    let good: Vec<bool> = window
        .iter()
        .map(|(_, raw)| {
            let Some(raw) = raw else { return false };
            (degrees(raw.eyes[0].offset) - degrees(raw.eyes[1].offset) - apart).abs() < 6.0
                && raw.eyes.iter().enumerate().all(|(e, eye)| {
                    let half = (distance(eye.corners[0], eye.corners[1]) / 2.0).max(1e-9);
                    let (s, t) = (eye.offset * 2.0 * eye.radius / half, eye.across * 2.0 * eye.radius / half);
                    opening(eye) > 0.6 * open[e]
                        && (eye.radius / radius[e].max(1e-9) - 1.0).abs() < 0.25
                        && poly(eye.upper, s) < t
                        && t < poly(eye.lower, s)
                })
        })
        .collect();
    (0..good.len()).map(|i| good[i.saturating_sub(1)..(i + 2).min(good.len())].iter().all(|g| *g)).collect()
}

/// The turn towards the lens of each frame of `window`, in degrees. A frame that does not show where the eyes look
/// takes it from the ones around it; a steady gaze is averaged and a jump of the eyes stays one.
fn turns(window: &[(i64, Option<Raw>)]) -> Vec<f32> {
    let n = window.len();
    let around = |i: usize, by: usize| i.saturating_sub(by)..(i + by + 1).min(n);
    let yaws: Vec<f32> = (0..n)
        .map(|i| {
            let near = window[around(i, STEADY.0)].iter().filter_map(|(_, r)| r.as_ref().map(|r| r.yaw));
            median(&mut near.collect::<Vec<_>>())
        })
        .collect();
    let good = trusted(window);
    let known: Vec<(i64, f32)> = (0..n)
        .filter(|&i| good[i])
        .filter_map(|i| window[i].1.as_ref().map(|raw| (window[i].0, aside(raw, yaws[i]))))
        .collect();
    let (gaze, hold): (Vec<f32>, Vec<f32>) = window
        .iter()
        .map(|&(t, _)| {
            let after = known.partition_point(|(k, _)| *k < t);
            let (before, after) = (after.checked_sub(1).map(|i| known[i]), known.get(after).copied());
            let weight = |k: i64| 1.0 - smoothstep(BRIDGE_US, (t - k).abs() as f32);
            match (before, after) {
                (Some((a, x)), Some((b, y))) => {
                    let share = (t - a) as f32 / (b - a).max(1) as f32;
                    (x + (y - x) * share, weight(a).max(weight(b)))
                }
                (Some((k, x)), None) | (None, Some((k, x))) => (x, weight(k)),
                (None, None) => (0.0, 0.0),
            }
        })
        .unzip();
    let calm: Vec<f32> = (0..n).map(|i| median(&mut gaze[around(i, FILTER)].to_vec())).collect();
    (0..n)
        .map(|i| {
            let (mut sum, mut total) = (0.0, 0.0);
            for &v in &calm[around(i, STEADY.0)] {
                let w = (-((v - calm[i]) / STEADY.1).powi(2) / 2.0).exp();
                sum += w * v;
                total += w;
            }
            let off = sum / total;
            let strength =
                hold[i] * (1.0 - smoothstep(FADE_DEG, off.abs())) * (1.0 - smoothstep(YAW_DEG, yaws[i].abs()));
            -(1.0 - KEEP) * off * strength
        })
        .collect()
}

/// The frames `own` of `window` with their turn towards the lens, each eye the median of the frames around it unless
/// it moves too fast for that, as in a blink.
fn filtered(window: &[(i64, Option<Raw>)], own: std::ops::Range<usize>) -> Vec<(i64, EyeFrame)> {
    let turns = turns(window);
    own.map(|i| {
        let (t, centre) = window[i];
        let Some(centre) = centre else { return (t, EyeFrame::default()) };
        let around = i.saturating_sub(FILTER)..(i + FILTER + 1).min(window.len());
        let near: Vec<&Raw> = window[around].iter().filter_map(|(_, r)| r.as_ref()).collect();
        let eyes = [0, 1].map(|e| {
            let med = |f: &dyn Fn(&Eye) -> f32| median(&mut near.iter().map(|r| f(&r.eyes[e])).collect::<Vec<_>>());
            let now = centre.eyes[e];
            let eye = Eye {
                corners: [0, 1].map(|c| [0, 1].map(|k| med(&|eye: &Eye| eye.corners[c][k]))),
                offset: med(&|eye: &Eye| eye.offset),
                across: med(&|eye: &Eye| eye.across),
                radius: med(&|eye: &Eye| eye.radius),
                upper: [0, 1, 2].map(|k| med(&|eye: &Eye| eye.upper[k])),
                lower: [0, 1, 2].map(|k| med(&|eye: &Eye| eye.lower[k])),
            };
            let width = distance(now.corners[0], now.corners[1]);
            let lag = [
                distance(eye.corners[0], now.corners[0]),
                distance(eye.corners[1], now.corners[1]),
                (eye.offset * eye.radius - now.offset * now.radius).abs() * 2.0,
                (eye.across * eye.radius - now.across * now.radius).abs() * 2.0,
                (eye.upper[2] - now.upper[2]).abs() * width / 2.0,
                (eye.lower[2] - now.lower[2]).abs() * width / 2.0,
            ];
            if lag.iter().any(|&by| by > LAG * width) { now } else { eye }
        });
        (t, EyeFrame { eyes, turn: turns[i] })
    })
    .collect()
}

/// How far each iris moves along its eye, in iris diameters, to look into the lens; `None` when they stay.
pub(crate) fn shifts(frame: &EyeFrame) -> Option<[f32; 2]> {
    if frame.turn.abs() < 0.05 {
        return None;
    }
    Some(frame.eyes.map(|eye| {
        let to = ((degrees(eye.offset) + frame.turn).to_radians().sin() / IRIS_OVER_RADIUS).clamp(-1.0, 1.0);
        to - eye.offset
    }))
}

/// `frame` with each iris moved by `shifts` (iris diameters) along its eye, under its lids, which stay put; the eyes
/// are in the upright picture, and the frame is stored turned by `rotation` and maybe mirrored, as `texture_uv` reads
/// it. Pixels the irises do not move keep their exact values.
pub(crate) fn correct(frame: &RgbaFrame, eyes: &EyeFrame, shifts: [f32; 2], rotation: u32, mirror: bool) -> RgbaFrame {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (uw, uh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    let scale = uw as f32;
    let pixels = Pixels { data: &frame.data, texels: frame.texels, width: w, height: h };
    let mut out = (*frame.data).clone();
    let stored = |x: f32, y: f32| {
        let [u, v] = texture_uv(x / uw as f32, y / uh as f32, rotation, mirror);
        [u * w as f32, v * h as f32]
    };
    for (eye, shift) in eyes.eyes.iter().zip(shifts) {
        let r = eye.radius * scale;
        let moved = shift * 2.0 * r;
        let (a, b) = (eye.corners[0].map(|v| v * scale), eye.corners[1].map(|v| v * scale));
        let half = distance(a, b) / 2.0;
        // An eye a few pixels wide, as in a small proxy, has nothing to move.
        if moved.abs() < 0.01 || r < 0.5 || half < 2.0 || !moved.is_finite() {
            continue;
        }
        let axis = [(b[0] - a[0]) / (2.0 * half), (b[1] - a[1]) / (2.0 * half)];
        let normal = [-axis[1], axis[0]];
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let top = |s: f32| poly(eye.upper, s / half) * half;
        let bottom = |s: f32| poly(eye.lower, s / half) * half;
        let target = [eye.offset * 2.0 * r + moved, eye.across * 2.0 * r];
        let reach = 1.4 * half;
        let (x0, x1) =
            (((mid[0] - reach).floor().max(0.0)) as usize, ((mid[0] + reach).ceil().max(0.0) as usize).min(uw));
        let (y0, y1) =
            (((mid[1] - reach).floor().max(0.0)) as usize, ((mid[1] + reach).ceil().max(0.0) as usize).min(uh));
        for y in y0..y1 {
            for x in x0..x1 {
                let q = [x as f32 + 0.5 - mid[0], y as f32 + 0.5 - mid[1]];
                let (s, t) = (q[0] * axis[0] + q[1] * axis[1], q[0] * normal[0] + q[1] * normal[1]);
                let edge = (t - top(s)).min(bottom(s) - t).min(half - s.abs());
                let inside = smoothstep((-0.5, 0.5), edge);
                if inside <= 0.0 {
                    continue;
                }
                let near = 1.0 - smoothstep((r + 0.3, r + 0.3 + 0.7 * half), (s - target[0]).hypot(t - target[1]));
                let by = near * moved;
                if by.abs() < 1e-3 {
                    continue;
                }
                let from_s = (s - by).clamp(-half + LID_MARGIN, half - LID_MARGIN);
                let (lo, hi) = (top(from_s) + LID_MARGIN, bottom(from_s) - LID_MARGIN);
                let from_t = if lo < hi { t.clamp(lo, hi) } else { (lo + hi) / 2.0 };
                // Cubic where its 4×4 reach stays inside the lids, else bilinear, so no lash bleeds in.
                let sharp = from_s.abs() < half - 2.5 && from_t > top(from_s) + 2.5 && from_t < bottom(from_s) - 2.5;
                let from = stored(
                    mid[0] + from_s * axis[0] + from_t * normal[0],
                    mid[1] + from_s * axis[1] + from_t * normal[1],
                );
                let sample = if sharp { pixels.cubic(from) } else { pixels.bilinear(from) };
                let to = stored(x as f32 + 0.5, y as f32 + 0.5);
                let (tx, ty) = ((to[0] as usize).min(w - 1), (to[1] as usize).min(h - 1));
                let old = pixels.get(tx, ty);
                pixels.put(&mut out, tx, ty, std::array::from_fn(|c| inside * sample[c] + (1.0 - inside) * old[c]));
            }
        }
    }
    RgbaFrame { data: Arc::new(out), ..frame.clone() }
}

struct Pixels<'a> {
    data: &'a [u8],
    texels: Texels,
    width: usize,
    height: usize,
}

impl Pixels<'_> {
    fn get(&self, x: usize, y: usize) -> [f32; 4] {
        let i = (y * self.width + x) * 4;
        match self.texels {
            Texels::Rgba8 => std::array::from_fn(|c| self.data[i + c] as f32),
            Texels::Rgba16Float => std::array::from_fn(|c| {
                let at = (i + c) * 2;
                half::f16::from_le_bytes([self.data[at], self.data[at + 1]]).to_f32()
            }),
        }
    }

    fn put(&self, out: &mut [u8], x: usize, y: usize, value: [f32; 4]) {
        let i = (y * self.width + x) * 4;
        for (c, v) in value.into_iter().enumerate() {
            match self.texels {
                Texels::Rgba8 => out[i + c] = v.round().clamp(0.0, 255.0) as u8,
                Texels::Rgba16Float => {
                    let at = (i + c) * 2;
                    out[at..at + 2].copy_from_slice(&half::f16::from_f32(v).to_le_bytes());
                }
            }
        }
    }

    fn clamped(&self, x: i64, y: i64) -> [f32; 4] {
        self.get(x.clamp(0, self.width as i64 - 1) as usize, y.clamp(0, self.height as i64 - 1) as usize)
    }

    /// At a point in pixel coordinates, pixel centres at .5.
    fn bilinear(&self, [x, y]: [f32; 2]) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) =
            (self.clamped(x0, y0), self.clamped(x0 + 1, y0), self.clamped(x0, y0 + 1), self.clamped(x0 + 1, y0 + 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }

    /// Catmull-Rom, kept within the four nearest pixels so a dark iris on white gets no halo.
    fn cubic(&self, [x, y]: [f32; 2]) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let weights = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [
                (-t3 + 2.0 * t2 - t) / 2.0,
                (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0,
                (-3.0 * t3 + 4.0 * t2 + t) / 2.0,
                (t3 - t2) / 2.0,
            ]
        };
        let (wx, wy) = (weights(fx), weights(fy));
        let mut sum = [0.0; 4];
        for (j, wy) in wy.iter().enumerate() {
            for (i, wx) in wx.iter().enumerate() {
                let p = self.clamped(x0 - 1 + i as i64, y0 - 1 + j as i64);
                for k in 0..4 {
                    sum[k] += p[k] * wx * wy;
                }
            }
        }
        let near =
            [self.clamped(x0, y0), self.clamped(x0 + 1, y0), self.clamped(x0, y0 + 1), self.clamped(x0 + 1, y0 + 1)];
        std::array::from_fn(|k| {
            let (lo, hi) = near.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
            sum[k].clamp(lo, hi)
        })
    }
}

/// Measured eyes as the renderer reads them, keeping the chunks it read last.
pub(crate) struct Eyes {
    dir: PathBuf,
    chunks: HashMap<PathBuf, Arc<Vec<(i64, EyeFrame)>>>,
}

/// What the renderer finds for a frame of a clip with eye contact.
pub(crate) enum Found {
    Eyes(EyeFrame),
    /// Measured, but the chunk holds no such frame.
    Nothing,
    /// Not measured yet.
    Missing,
}

impl Eyes {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir, chunks: HashMap::new() }
    }

    /// The eyes of the frame of `source` the decoder gave at `t_us` for source time `at_us`, from the chunk of
    /// `at_us`, which export reads too; a frame that is not the one shown there, such as one late in playback, is
    /// looked for in its own chunk.
    pub(crate) fn find(&mut self, source: &str, at_us: i64, t_us: i64) -> Found {
        let key = file_key(source);
        let (shown, own) = (chunk_of(at_us), chunk_of(t_us));
        let found = self
            .frame(chunk_path(&self.dir, &key, shown), t_us, own != shown)
            .or_else(|| (own != shown).then(|| self.frame(chunk_path(&self.dir, &key, own), t_us, false))?);
        match found {
            None => Found::Missing,
            Some(Some(frame)) => Found::Eyes(frame),
            Some(None) => Found::Nothing,
        }
    }

    /// In one chunk, the eyes at `t_us`, exactly that frame's when `exact`, else the last one's before it; `None`
    /// when the chunk is not made, `Some(None)` when it holds no such frame.
    fn frame(&mut self, path: PathBuf, t_us: i64, exact: bool) -> Option<Option<EyeFrame>> {
        let chunk = self.chunk(path)?;
        let i = chunk.partition_point(|(t, _)| *t <= t_us + NEAR_US).checked_sub(1);
        Some(i.filter(|&i| !exact || chunk[i].0 >= t_us - NEAR_US).map(|i| chunk[i].1))
    }

    fn chunk(&mut self, path: PathBuf) -> Option<Arc<Vec<(i64, EyeFrame)>>> {
        if let Some(chunk) = self.chunks.get(&path) {
            return Some(chunk.clone());
        }
        if self.chunks.len() > KEPT_CHUNKS {
            self.chunks.clear();
        }
        let chunk = Arc::new(read_chunk(&path)?);
        self.chunks.insert(path, chunk.clone());
        Some(chunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Transfer;

    /// A grey picture with a dark iris in a white eye between two lids, upright 200×100, and its measurement.
    fn picture(rotation: u32) -> (RgbaFrame, EyeFrame) {
        let (uw, uh) = (200usize, 100usize);
        let (w, h) = if rotation % 180 == 90 { (uh, uw) } else { (uw, uh) };
        let mut data = vec![0u8; w * h * 4];
        for y in 0..uh {
            for x in 0..uw {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let inside = (fx - 100.0).abs() < 40.0 && (fy - 50.0).abs() < 12.0;
                let iris = (fx - 100.0).hypot(fy - 50.0) < 8.0;
                let v = if iris {
                    20
                } else if inside {
                    235
                } else {
                    120
                };
                let [u, vv] = texture_uv(fx / uw as f32, fy / uh as f32, rotation, false);
                let (sx, sy) = ((u * w as f32) as usize, (vv * h as f32) as usize);
                data[(sy * w + sx) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let width = uw as f32;
        let eye = Eye {
            corners: [[60.0 / width, 50.0 / width], [140.0 / width, 50.0 / width]],
            offset: 0.0,
            across: 0.0,
            radius: 8.0 / width,
            upper: [0.0, 0.0, -0.3],
            lower: [0.0, 0.0, 0.3],
        };
        let mut second = eye;
        second.corners = [[1.0, 1.0], [1.0001, 1.0]];
        let frame = RgbaFrame {
            t_us: 0,
            width: w as u32,
            height: h as u32,
            data: Arc::new(data),
            transfer: Transfer::Sdr,
            texels: Texels::Rgba8,
        };
        (frame, EyeFrame { eyes: [eye, second], turn: 0.0 })
    }

    /// Where the iris's dark pixels are on average, in the upright picture.
    fn iris_x(frame: &RgbaFrame, rotation: u32) -> f32 {
        let (w, h) = (frame.width as usize, frame.height as usize);
        let (uw, uh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
        let (mut sum, mut n) = (0.0, 0.0);
        for y in 0..uh {
            for x in 0..uw {
                let [u, v] = texture_uv((x as f32 + 0.5) / uw as f32, (y as f32 + 0.5) / uh as f32, rotation, false);
                let (sx, sy) = ((u * w as f32) as usize, (v * h as f32) as usize);
                // The iris (20), not the skin (120) or the white (235).
                let dark = 1.0 - frame.data[(sy * w + sx) * 4] as f32 / 255.0;
                if dark > 0.75 {
                    sum += x as f32 * dark;
                    n += dark;
                }
            }
        }
        sum / n
    }

    #[test]
    fn an_iris_moves_along_its_eye_in_the_upright_picture_and_nothing_else_does() {
        for rotation in [0, 90] {
            let (frame, eyes) = picture(rotation);
            let before = iris_x(&frame, rotation);
            // A quarter of the iris's 16 px diameter: 4 px to the right of the picture.
            let moved = correct(&frame, &eyes, [0.25, 0.0], rotation, false);
            let by = iris_x(&moved, rotation) - before;
            assert!((by - 4.0).abs() < 0.6, "rotation {rotation}: the iris moved {by} px");
            let changed = frame.data.iter().zip(moved.data.iter()).filter(|(a, b)| a != b).count();
            assert!(changed > 0);
            // The lids and the skin stay as they were.
            for (i, (a, b)) in frame.data.iter().zip(moved.data.iter()).enumerate() {
                if a != b {
                    assert!(*a >= 20 && *a <= 235 && *b >= 20 && *b <= 235, "pixel {} changed from {a} to {b}", i / 4);
                    assert_ne!(*a, 120, "the skin around the eye moved");
                }
            }
        }
    }

    /// Three seconds at 30 fps of eyes that look `gaze` degrees aside of straight ahead, blinking for `blink` frames.
    fn reading(gaze: f32, yaw: f32, blink: std::ops::Range<usize>) -> Vec<(i64, Option<Raw>)> {
        (0..90)
            .map(|i| {
                let lids = if blink.contains(&i) { 0.02 } else { 0.3 };
                let eye = Eye {
                    corners: [[0.4, 0.3], [0.44, 0.3]],
                    offset: gaze.to_radians().sin() / IRIS_OVER_RADIUS,
                    across: 0.0,
                    radius: 0.009,
                    upper: [0.0, 0.0, -lids],
                    lower: [0.0, 0.0, lids],
                };
                (i as i64 * 33_333, Some(Raw { eyes: [eye; 2], yaw }))
            })
            .collect()
    }

    #[test]
    fn eyes_that_read_beside_the_lens_the_whole_take_turn_to_it_through_blinks_too() {
        let take = filtered(&reading(12.0, 0.0, 40..46), 0..90);
        assert!(take.iter().all(|(_, f)| (f.turn + 13.5).abs() < 0.1), "{:?}", take.iter().map(|(_, f)| f.turn));
        let at_lens = filtered(&reading(0.0, 0.0, 40..46), 0..90);
        assert!(at_lens.iter().all(|(_, f)| f.turn.abs() < 0.1));
    }
}
