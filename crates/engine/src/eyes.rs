//! Eye contact, experimental: a speaker who reads a script from a line just below the lens, head towards it, gets
//! their eyes turned back to the lens. Viewers are far less sensitive to a gaze a little below their eyes than to
//! one beside or above them (Chen, CHI 2002), so only the sideways part is corrected: each iris slides along its eye
//! under lids that stay put, to a quarter of how far it is from where the eyes look most of the take as the project shows it, which for a
//! column of text centred under the lens is the lens, so reading still moves the eyes a little. Glances further
//! away, blinks and turns of the head fade the correction out, both eyes together. Research and measurements:
//! docs/research/2026-12-14-eye-contact.md.
//!
//! The eyes are measured once per file in the background and kept per file like person mattes (`crate::matte`), in
//! the same 2 s chunks of source time. Each chunk is measured from its own stretch of the file with half a second
//! more on each side, so it comes out the same whichever chunks were measured with it. Measuring needs a face model,
//! which this crate does not run: the caller passes one in (`nuzky_vision::eyes`). The renderer moves the pixels of
//! the decoded frame before anything else draws it, so the preview, export, effects and HDR all show the same eyes.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};

use crate::audio::lock_cache;
use crate::gpu::{Texels, texture_uv};
use crate::matte::{CHUNK_US, WHOLE_CLIP, chunk_of, remove_others, shown_chunks, upright_pixels};
use crate::media::{RgbaFrame, VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, ClipContent, Project};

/// Raised whenever the eyes are measured differently, so measurements made before are made again.
pub const EYES_VERSION: &str = "e1";
/// Measured on each side of a chunk, so its filters see the same frames whichever chunks ran with it.
const CONTEXT_US: i64 = 500_000;
/// The longer side of the picture the face model looks at: the eyes of a 4K take keep their detail.
const ANALYSIS_LONG_SIDE: u32 = 1920;
const MAGIC: &[u8; 4] = b"NZE1";
/// Most frames a chunk can hold: 2 s at 240 fps, with room for odd timestamps.
const MAX_FRAMES: usize = 1024;
/// Chunks a renderer keeps read.
const KEPT_CHUNKS: usize = 8;
/// The share of the distance from the lens that remains, so reading still moves the eyes.
const KEEP: f32 = 0.25;
/// Degrees from the lens over which the correction fades out: further is a glance the speaker meant.
const FADE_DEG: (f32, f32) = (6.0, 10.0);
/// Degrees the head turns from where it mostly is over which the correction fades out.
const YAW_DEG: (f32, f32) = (8.0, 15.0);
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
    /// The head's turn, in degrees.
    pub yaw: f32,
    /// How much of the correction may apply, 0 to 1: none while an eye blinks or is measured badly, easing in and
    /// out over a few frames.
    pub weight: f32,
}

const FLOATS: usize = 2 * 13 + 2;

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
        out[26] = self.yaw;
        out[27] = self.weight;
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
        EyeFrame { eyes: [eye(&f[..13]), eye(&f[13..26])], yaw: f[26], weight: f[27] }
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

/// The chunks of `asset`'s file that the project's clips with eye contact show, whose eyes give the reference, so the
/// clips cut from one take turn the eyes the same way and a split shows no jump.
pub(crate) fn shown_of(project: &Project, asset: &Asset) -> BTreeSet<i64> {
    needed(project).into_iter().find(|(a, _)| a.path == asset.path).map(|(_, chunks)| chunks).unwrap_or_default()
}

/// What `needed` asks for that is not measured yet.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    needed(project)
        .into_iter()
        .filter_map(|(asset, chunks)| {
            let key = file_key(&asset.path);
            let left: BTreeSet<i64> =
                chunks.into_iter().filter(|&c| !chunk_path(cache_dir, &key, c).exists()).collect();
            (!left.is_empty()).then_some((asset, left))
        })
        .collect()
}

/// Fails when a clip with eye contact shows a frame whose eyes are not measured yet, naming the file.
pub fn check(cache_dir: &Path, project: &Project) -> Result<()> {
    if let Some((asset, _)) = missing(cache_dir, project).first() {
        bail!("EYES_MISSING: the eyes in {} are not measured yet", asset.name);
    }
    Ok(())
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
    let mut runs: Vec<(i64, i64)> = Vec::new();
    for c in todo {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == c => run.1 = c,
            _ => runs.push((c, c)),
        }
    }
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
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.part", crate::edit::new_id()));
    let result = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    result.context("CACHE_UNAVAILABLE: writing the measured eyes")?;
    remove_others(path);
    Ok(())
}

/// A chunk as read back; a damaged file reads as missing and is measured again.
fn read_chunk(path: &Path) -> Option<Vec<(i64, EyeFrame)>> {
    let bytes = std::fs::read(path).ok()?;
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

/// The frames `own` of `window`, each the median of the frames around it, with the weight of the correction: none
/// where a frame is missing, an eye is closing, an iris has the wrong size or lies outside its lids, or the eyes
/// disagree, eased over a few frames so it never switches within one.
fn filtered(window: &[(i64, Option<Raw>)], own: std::ops::Range<usize>) -> Vec<(i64, EyeFrame)> {
    let present: Vec<&Raw> = window.iter().filter_map(|(_, r)| r.as_ref()).collect();
    let typical = |f: &dyn Fn(&Raw) -> f32| median(&mut present.iter().map(|r| f(r)).collect::<Vec<_>>());
    let open = [0, 1].map(|e| typical(&|r: &Raw| opening(&r.eyes[e])));
    let radius = [0, 1].map(|e| typical(&|r: &Raw| r.eyes[e].radius));
    let apart = typical(&|r: &Raw| degrees(r.eyes[0].offset) - degrees(r.eyes[1].offset));
    let trust: Vec<f32> = window
        .iter()
        .map(|(_, raw)| {
            let Some(raw) = raw else { return 0.0 };
            let mut w =
                1.0 - smoothstep((4.0, 6.0), (degrees(raw.eyes[0].offset) - degrees(raw.eyes[1].offset) - apart).abs());
            for (e, eye) in raw.eyes.iter().enumerate() {
                w *= smoothstep((0.5, 0.7), opening(eye) / open[e].max(1e-6));
                w *= 1.0 - smoothstep((0.15, 0.25), (eye.radius / radius[e].max(1e-9) - 1.0).abs());
                let half = (distance(eye.corners[0], eye.corners[1]) / 2.0).max(1e-9);
                let (s, t) = (eye.offset * 2.0 * eye.radius / half, eye.across * 2.0 * eye.radius / half);
                if !(poly(eye.upper, s) < t && t < poly(eye.lower, s)) {
                    w = 0.0;
                }
            }
            w
        })
        .collect();
    let around = |i: usize| i.saturating_sub(FILTER)..(i + FILTER + 1).min(window.len());
    let lowest: Vec<f32> = (0..window.len()).map(|i| trust[around(i)].iter().copied().fold(1.0, f32::min)).collect();
    own.map(|i| {
        let (t, centre) = window[i];
        let Some(centre) = centre else { return (t, EyeFrame::default()) };
        let near: Vec<&Raw> = window[around(i)].iter().filter_map(|(_, r)| r.as_ref()).collect();
        let med = |f: &dyn Fn(&Raw) -> f32| median(&mut near.iter().map(|r| f(r)).collect::<Vec<_>>());
        let mut frame = EyeFrame {
            eyes: centre.eyes,
            yaw: med(&|r: &Raw| r.yaw),
            weight: lowest[around(i)].iter().sum::<f32>() / (2 * FILTER + 1) as f32,
        };
        for (e, eye) in frame.eyes.iter_mut().enumerate() {
            for c in 0..2 {
                for k in 0..2 {
                    eye.corners[c][k] = med(&|r: &Raw| r.eyes[e].corners[c][k]);
                }
            }
            eye.offset = med(&|r: &Raw| r.eyes[e].offset);
            eye.across = med(&|r: &Raw| r.eyes[e].across);
            eye.radius = med(&|r: &Raw| r.eyes[e].radius);
            for k in 0..3 {
                eye.upper[k] = med(&|r: &Raw| r.eyes[e].upper[k]);
                eye.lower[k] = med(&|r: &Raw| r.eyes[e].lower[k]);
            }
        }
        (t, frame)
    })
    .collect()
}

/// Where each eye looks most of the take as the project shows it, in degrees, and where the head is turned then: for
/// a speaker reading a column of text centred under the lens, or talking into it, that is the lens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reference {
    looks: [f32; 2],
    yaw: f32,
}

impl Reference {
    /// The median of the frames the correction could apply to; `None` with too few of them.
    fn of<'a>(frames: impl Iterator<Item = &'a EyeFrame>) -> Option<Reference> {
        let good: Vec<&EyeFrame> = frames.filter(|f| f.weight >= 0.9).collect();
        if good.len() < 15 {
            return None;
        }
        let med = |f: &dyn Fn(&EyeFrame) -> f32| median(&mut good.iter().map(|g| f(g)).collect::<Vec<_>>());
        Some(Reference {
            looks: [0, 1].map(|e| med(&|g: &EyeFrame| degrees(g.eyes[e].offset))),
            yaw: med(&|g: &EyeFrame| g.yaw),
        })
    }
}

/// How far each iris moves along its eye, in iris diameters, to bring the eyes towards where they look most of the
/// take; `None` when they stay.
pub(crate) fn shifts(frame: &EyeFrame, reference: &Reference) -> Option<[f32; 2]> {
    let looks = [0, 1].map(|e| degrees(frame.eyes[e].offset));
    let off = (looks[0] - reference.looks[0] + looks[1] - reference.looks[1]) / 2.0;
    let strength = frame.weight.clamp(0.0, 1.0)
        * (1.0 - smoothstep(FADE_DEG, off.abs()))
        * (1.0 - smoothstep(YAW_DEG, (frame.yaw - reference.yaw).abs()));
    let turn = -(1.0 - KEEP) * off * strength;
    if turn.abs() < 0.05 {
        return None;
    }
    Some([0, 1].map(|e| {
        let to = ((looks[e] + turn).to_radians().sin() / IRIS_OVER_RADIUS).clamp(-1.0, 1.0);
        to - frame.eyes[e].offset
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

/// Measured eyes as the renderer reads them, keeping the chunks it read last and the reference of each set of chunks
/// of a file that clips show.
pub(crate) struct Eyes {
    dir: PathBuf,
    chunks: HashMap<PathBuf, Arc<Vec<(i64, EyeFrame)>>>,
    references: HashMap<(String, Vec<i64>), Option<Reference>>,
}

/// What the renderer finds for a frame of a clip with eye contact.
pub(crate) enum Found {
    /// The eyes and the reference to bring them back to.
    Eyes(EyeFrame, Reference),
    /// Measured, but nothing to correct: no face in the frame, or too few open eyes in the take.
    Nothing,
    /// Not measured yet.
    Missing,
}

impl Eyes {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir, chunks: HashMap::new(), references: HashMap::new() }
    }

    /// The eyes of the frame of `source` the decoder gave at `t_us` for source time `at_us`, from the chunk of
    /// `at_us`, which export reads too; a frame that is not the one shown there, such as one late in playback, is
    /// looked for in its own chunk. `shown` names the chunks of the file the clips show, whose eyes give the reference,
    /// so it waits until they are all measured.
    pub(crate) fn find(&mut self, source: &str, shown: &BTreeSet<i64>, at_us: i64, t_us: i64) -> Found {
        let key = file_key(source);
        let stretch = (key.clone(), shown.iter().copied().collect::<Vec<_>>());
        let reference = match self.references.get(&stretch) {
            Some(reference) => *reference,
            None => {
                // Checked before anything is read: while a long take is measured, every frame would read all the
                // chunks done so far.
                if shown.iter().any(|&c| !chunk_path(&self.dir, &key, c).exists()) {
                    return Found::Missing;
                }
                let mut chunks = Vec::new();
                for &c in shown {
                    match read_chunk(&chunk_path(&self.dir, &key, c)) {
                        Some(chunk) => chunks.push(chunk),
                        None => return Found::Missing,
                    }
                }
                let reference = Reference::of(chunks.iter().flatten().map(|(_, f)| f));
                self.references.insert(stretch, reference);
                reference
            }
        };
        let (shown, own) = (chunk_of(at_us), chunk_of(t_us));
        let found = self
            .frame(chunk_path(&self.dir, &key, shown), t_us, own != shown)
            .or_else(|| (own != shown).then(|| self.frame(chunk_path(&self.dir, &key, own), t_us, false))?);
        match (found, reference) {
            (None, _) => Found::Missing,
            (Some(Some(frame)), Some(reference)) => Found::Eyes(frame, reference),
            (Some(_), _) => Found::Nothing,
        }
    }

    /// In one chunk, the eyes at `t_us`, exactly that frame's when `exact`, else the last one's before it; `None`
    /// when the chunk is not made, `Some(None)` when it holds no such frame.
    fn frame(&mut self, path: PathBuf, t_us: i64, exact: bool) -> Option<Option<EyeFrame>> {
        let chunk = self.chunk(path)?;
        let i = chunk.partition_point(|(t, _)| *t <= t_us).checked_sub(1);
        Some(i.filter(|&i| !exact || chunk[i].0 == t_us).map(|i| chunk[i].1))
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
        (frame, EyeFrame { eyes: [eye, second], yaw: 0.0, weight: 1.0 })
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

    #[test]
    fn no_shift_leaves_every_pixel_as_it_was() {
        let (frame, eyes) = picture(0);
        assert_eq!(correct(&frame, &eyes, [0.0, 0.0], 0, false).data, frame.data);
    }

    #[test]
    fn the_correction_keeps_a_quarter_and_fades_for_glances_blinks_and_turns() {
        let eye = Eye { radius: 0.01, ..Default::default() };
        let at = |offset: f32, yaw: f32, weight: f32| {
            let looking = Eye { offset, ..eye };
            EyeFrame { eyes: [looking, looking], yaw, weight }
        };
        let reference = Reference { looks: [0.0, 0.0], yaw: 0.0 };
        let three = (3f32.to_radians().sin() / IRIS_OVER_RADIUS, 12f32.to_radians().sin() / IRIS_OVER_RADIUS);
        let moved = shifts(&at(three.0, 0.0, 1.0), &reference).unwrap();
        assert!(
            (degrees(three.0 + moved[0]) - 0.75).abs() < 0.01,
            "3° off keeps a quarter: {}",
            degrees(three.0 + moved[0])
        );
        assert!(shifts(&at(three.1, 0.0, 1.0), &reference).is_none(), "a glance 12° away stays");
        assert!(shifts(&at(three.0, 0.0, 0.0), &reference).is_none(), "a blink stays");
        assert!(shifts(&at(three.0, 20.0, 1.0), &reference).is_none(), "a turned head stays");
    }

    #[test]
    fn a_chunk_reads_back_as_written_and_a_damaged_one_as_missing() {
        let dir = std::env::temp_dir().join(format!("nuzky-eyes-{}", crate::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.0.e1.bin");
        let frame = EyeFrame { yaw: 3.0, weight: 0.5, ..picture(0).1 };
        write_chunk(&path, &[(0, frame), (33_333, EyeFrame::default())]).unwrap();
        assert_eq!(read_chunk(&path).unwrap(), vec![(0, frame), (33_333, EyeFrame::default())]);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(read_chunk(&path).is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}
