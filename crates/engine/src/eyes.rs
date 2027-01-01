//! Eye contact: a speaker who reads a script from a screen beside the lens gets their eyes turned back
//! to the lens. Eyes that look into the lens have their irises, taken together, in the middle of their eyes, but for
//! what comes with the turn of the head, so where the lens is follows from the face alone and nothing about the take
//! has to be known. `iris` finds each iris in the picture, `head` follows the head from frame to frame, `filter` turns
//! both into how far the eyes move and `draw` draws it. Research and measurements:
//! docs/research/2026-12-14-eye-contact.md.
//!
//! The eyes are measured once per file in the background and kept per file like person mattes (`crate::matte`), in
//! the same 2 s chunks of source time. Each chunk is measured from its own stretch of the file with 0.7 s
//! more on each side, so it comes out the same whichever chunks were measured with it. Measuring needs a face model,
//! which this crate does not run: the caller passes one in (`nuzky_vision::eyes`). The renderer moves the pixels of
//! the decoded frame before anything else draws it, so the preview, export, effects and HDR all show the same eyes.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;

use anyhow::{Context as _, Result};

use crate::audio::lock_cache;
use crate::gpu::{Texels, texture_uv};
use crate::matte::{
    CHUNK_US, WHOLE_CLIP, chunk_of, remove_others, runs_of, shown_chunks, turned, unmade, upright_pixels,
};
use crate::media::{RgbaFrame, VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, ClipContent, Project};
use crate::retime::NEAR_US;

mod draw;
mod filter;
mod head;
mod iris;

use filter::{Measured, Raw};

/// Raised whenever the eyes are measured differently, so measurements made before are made again.
pub const EYES_VERSION: &str = "e3";
/// Measured on each side of a chunk, so its filters see the same frames whichever chunks ran with it.
const CONTEXT_US: i64 = 700_000;
/// The longer side of the picture the face model looks at: the eyes of a 4K take keep their detail.
const ANALYSIS_LONG_SIDE: u32 = 1920;
const MAGIC: &[u8; 4] = b"NZE3";
/// Most frames a chunk can hold: 2 s at 240 fps, with room for odd timestamps.
const MAX_FRAMES: usize = 1024;
/// Chunks a renderer keeps read.
const KEPT_CHUNKS: usize = 8;
/// Frames of a second, at 30 fps, between two that try other sizes of the iris.
const SCAN_EVERY: i64 = 6;
/// An iris and an eyeball's radius, in mm.
const IRIS_MM: f32 = 11.7;
const BALL_MM: f32 = 12.0;

/// One eye as it is drawn, in the upright picture with its width as 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    /// Its corners, the one on the left of the picture first.
    corners: [[f32; 2]; 2],
    /// The iris's radius.
    radius: f32,
    /// The iris's middle from the middle of the corners, along them and across them towards the chin, in mm.
    iris: [f32; 2],
    /// The lids as polynomials, highest power first, of the way along the corners from their middle, both in halves of
    /// the corners' distance.
    upper: [f32; 5],
    lower: [f32; 5],
    /// How bright the white is on the side the iris leaves against its other side.
    white: [f32; 3],
    /// How much of its own white the side the iris leaves shows, 0 to 1.
    clean: f32,
}

/// The eyes of one frame and how far they turn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeFrame {
    /// The person's right eye, then their left.
    eyes: [Eye; 2],
    /// How far both irises move to the right of the picture, in mm.
    shift: f32,
    /// How far both eyes and their upper lids turn up, in degrees.
    lift: f32,
}

const FLOATS: usize = 2 * 21 + 2;

impl EyeFrame {
    fn to_floats(self) -> [f32; FLOATS] {
        let mut out = Vec::with_capacity(FLOATS);
        for eye in &self.eyes {
            out.extend(eye.corners.as_flattened());
            out.push(eye.radius);
            out.extend(eye.iris);
            out.extend(eye.upper);
            out.extend(eye.lower);
            out.extend(eye.white);
            out.push(eye.clean);
        }
        out.extend([self.shift, self.lift]);
        std::array::from_fn(|i| out[i])
    }

    fn from_floats(f: &[f32]) -> EyeFrame {
        let eye = |o: &[f32]| Eye {
            corners: [[o[0], o[1]], [o[2], o[3]]],
            radius: o[4],
            iris: [o[5], o[6]],
            upper: std::array::from_fn(|i| o[7 + i]),
            lower: std::array::from_fn(|i| o[12 + i]),
            white: [o[17], o[18], o[19]],
            clean: o[20],
        };
        EyeFrame { eyes: [eye(&f[..21]), eye(&f[21..42])], shift: f[42], lift: f[43] }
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

/// Finds the speaker's face in an upright RGBA frame with its width and height; `None` when it shows none. It leaves the
/// frame as it is.
pub type Find<'a, Face> = dyn FnMut(&mut Vec<u8>, (u32, u32)) -> Result<Option<Face>> + Send + 'a;
/// The 478 Face Mesh landmarks of a face in the frame's pixels (x, y and depth on the scale of x), or `None` when it is
/// no face after all.
pub type Landmarks<'a, Face> = dyn FnMut(&mut Vec<u8>, (u32, u32), &Face) -> Result<Option<Vec<[f32; 3]>>> + Send + 'a;

/// Frames that wait between two steps of `prepare`.
const WAITING: usize = 2;

/// Measures the `chunks` of `asset`'s eyes that are not measured yet, from the file itself. Reading the file, finding the
/// face and its landmarks and following the head run at once, each on the frame after the one the next step has. Other
/// callers for the same file wait for this one. An error from `progress` stops it and leaves no unfinished chunk.
pub fn prepare<Face: Send>(
    cache_dir: &Path,
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    find: &mut Find<Face>,
    landmarks: &mut Landmarks<Face>,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let _lock = lock_cache(&cache_dir.join("eyes").join(&key), &mut |p| progress(p))?;
    let todo: Vec<i64> = chunks.iter().copied().filter(|&c| !chunk_path(cache_dir, &key, c).exists()).collect();
    if todo.is_empty() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open_to_read(Path::new(&asset.path))?;
    let runs = runs_of(todo);
    let fps = if asset.fps > 0.0 { asset.fps.min(240.0) } else { 30.0 };
    let total =
        runs.iter().map(|(a, b)| ((b - a + 1) * CHUNK_US + 2 * CONTEXT_US) as f64 / 1e6 * fps).sum::<f64>().max(1.0);
    let (w, h) = decoder.source_size();
    let scale = (ANALYSIS_LONG_SIDE as f32 / w.max(h).max(1) as f32).min(1.0);
    let size = ((w as f32 * scale).round().max(2.0) as u32, (h as f32 * scale).round().max(2.0) as u32);
    let (upright, shown) = upright_pixels(size, asset);
    fn as_picture(rgba: &[u8], (width, height): (u32, u32)) -> iris::Picture<'_> {
        iris::Picture { rgba, width: width as usize, height: height as usize }
    }
    let mut done = 0.0;
    for (first, last) in runs {
        let (start, end) = (first * CHUNK_US - CONTEXT_US, (last + 1) * CHUNK_US + CONTEXT_US);
        decoder.seek(start.max(0))?;
        let (read, to_find) = sync_channel::<Result<(i64, Vec<u8>)>>(WAITING);
        let (found, to_measure) = sync_channel(WAITING);
        let (measured, to_follow) = sync_channel(WAITING);
        let (decoder, shown, find, landmarks) = (&mut decoder, &shown, &mut *find, &mut *landmarks);
        // A step whose receiver is gone stops: the steps after it ended, and the last one says why.
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let mut next = || -> Result<Option<(i64, Vec<u8>)>> {
                    while let Some((t, frame)) = decoder.next_frame()? {
                        if t >= end {
                            break;
                        }
                        if t >= start {
                            let rgba = decoder.convert(&frame, t, size.0, size.1)?;
                            return Ok(Some((t, turned(&rgba.data, shown))));
                        }
                    }
                    Ok(None)
                };
                while let Some(frame) = next().transpose() {
                    if read.send(frame).is_err() {
                        return;
                    }
                }
            });
            scope.spawn(move || {
                for frame in to_find {
                    let face = frame.and_then(|(t, mut rgba)| Ok((t, find(&mut rgba, upright)?, rgba)));
                    if found.send(face).is_err() {
                        return;
                    }
                }
            });
            scope.spawn(move || {
                for frame in to_measure {
                    let raw = frame.and_then(|(t, face, mut rgba)| {
                        let points = face.map(|face| landmarks(&mut rgba, upright, &face)).transpose()?.flatten();
                        let scan = (t as f64 / 1e6 * fps).round() as i64 % SCAN_EVERY == 0;
                        let raw = points.and_then(|points| Raw::of(as_picture(&rgba, upright), points, scan));
                        anyhow::Ok((t, raw, rgba))
                    });
                    if measured.send(raw).is_err() {
                        return;
                    }
                }
            });
            let mut frames: Vec<Measured> = Vec::new();
            let mut before = None;
            let mut next = first;
            for frame in to_follow {
                let (t, raw, rgba) = frame?;
                // A later frame at the same time is the one shown.
                if frames.last().is_some_and(|last| last.t_us == t) {
                    frames.pop();
                }
                let (measured, seen) = Measured::next(t, as_picture(&rgba, upright), raw, before.as_ref());
                (before, _) = (seen, frames.push(measured));
                // A chunk is written once the frames after it are in, so a job stopped later keeps it.
                while next <= last && t >= (next + 1) * CHUNK_US + CONTEXT_US {
                    write_measured(cache_dir, &key, next, &frames, upright.0)?;
                    next += 1;
                    frames.retain(|f| f.t_us >= next * CHUNK_US - CONTEXT_US);
                }
                done += 1.0;
                progress((done / total).min(1.0) as f32)?;
            }
            for c in next..=last {
                write_measured(cache_dir, &key, c, &frames, upright.0)?;
            }
            anyhow::Ok(())
        })?;
    }
    Ok(())
}

/// Writes chunk `c` from the measured `frames` around it, in a picture `width` wide.
fn write_measured(cache_dir: &Path, key: &str, c: i64, frames: &[Measured], width: u32) -> Result<()> {
    let (from, to) = (c * CHUNK_US, (c + 1) * CHUNK_US);
    let before = |t_us: i64| frames.partition_point(|f| f.t_us < t_us);
    let window = &frames[before(from - CONTEXT_US)..before(to + CONTEXT_US)];
    let within = |t_us: i64| window.partition_point(|f| f.t_us < t_us);
    // The chunk's own frames, after the one shown at its start.
    let own = within(from).saturating_sub(1)..within(to);
    write_chunk(&chunk_path(cache_dir, key, c), &filter::filtered(window, own, width as f64))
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

fn poly<T: Copy + Default + std::ops::Mul<Output = T> + std::ops::Add<Output = T>>(c: &[T], x: T) -> T {
    c.iter().fold(T::default(), |sum, &c| sum * x + c)
}

/// 0 at `a` or before, 1 at `b` or after, smooth between.
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smoothstep(edges: (f32, f32), x: f32) -> f32 {
    let t = ((x - edges.0) / (edges.1 - edges.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl EyeFrame {
    /// What `correct` moves, for telling corrected frames apart; `None` when the eyes stay as they are.
    pub(crate) fn moves(&self) -> Option<[u32; 2]> {
        (self.shift.abs() >= 0.02 || self.lift >= 0.1).then(|| [self.shift.to_bits(), self.lift.to_bits()])
    }
}

/// `frame` with its eyes turned; they are in the upright picture, and the frame is stored turned by `rotation` and
/// maybe mirrored, as `texture_uv` reads it. Pixels that do not move keep their exact values.
pub(crate) fn correct(frame: &RgbaFrame, eyes: &EyeFrame, rotation: u32, mirror: bool) -> RgbaFrame {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (uw, uh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    let mut out = (*frame.data).clone();
    let stored = |x: usize, y: usize| {
        let [u, v] = texture_uv((x as f32 + 0.5) / uw as f32, (y as f32 + 0.5) / uh as f32, rotation, mirror);
        ((v * h as f32) as usize).min(h - 1) * w + ((u * w as f32) as usize).min(w - 1)
    };
    for eye in &eyes.eyes {
        let Some(eye) = draw::Eye::of(eye, uw as f32) else { continue };
        let dx = eyes.shift * eye.millimetre();
        let dy = BALL_MM * eyes.lift.to_radians().sin() * eye.millimetre();
        let [x0, y0, x1, y1] = eye.reach(dy.max(0.0));
        let (x0, y0) = (x0.floor().max(0.0) as usize, y0.floor().max(0.0) as usize);
        let (x1, y1) = ((x1.ceil().max(0.0) as usize).min(uw), (y1.ceil().max(0.0) as usize).min(uh));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let places: Vec<usize> =
            (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| stored(x, y)).collect();
        let before = draw::Patch {
            x0: x0 as i64,
            y0: y0 as i64,
            width: x1 - x0,
            height: y1 - y0,
            pixels: places.iter().map(|&i| frame.texels.colour(&out, i)).collect(),
        };
        let mut after = if dx.abs() >= 0.02 { eye.turned(&before, dx) } else { before.clone() };
        if dy >= 0.05 {
            after = eye.lifted(&after, dy);
        }
        for ((&i, old), new) in places.iter().zip(&before.pixels).zip(&after.pixels) {
            if old != new {
                frame.texels.set_colour(&mut out, i, *new);
            }
        }
    }
    RgbaFrame { data: Arc::new(out), ..frame.clone() }
}

impl Texels {
    /// The colour of pixel `i`, 0 to 255.
    fn colour(self, data: &[u8], i: usize) -> [f32; 3] {
        std::array::from_fn(|c| match self {
            Texels::Rgba8 => data[i * 4 + c] as f32,
            Texels::Rgba16Float => {
                let at = i * 8 + c * 2;
                half::f16::from_le_bytes([data[at], data[at + 1]]).to_f32() * 255.0
            }
            Texels::Coded(_) => 0.0,
        })
    }

    fn set_colour(self, data: &mut [u8], i: usize, colour: [f32; 3]) {
        for (c, v) in colour.into_iter().enumerate() {
            match self {
                Texels::Rgba8 => data[i * 4 + c] = v.round().clamp(0.0, 255.0) as u8,
                Texels::Rgba16Float => {
                    let at = i * 8 + c * 2;
                    data[at..at + 2].copy_from_slice(&half::f16::from_f32(v / 255.0).to_le_bytes());
                }
                Texels::Coded(_) => {}
            }
        }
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

    const WIDTH: usize = 400;
    const HEIGHT: usize = 300;
    const EYES: [f32; 2] = [140.0, 260.0];
    const LINE: f32 = 120.0;
    const IRIS: f32 = LINE - 5.0;

    /// A face with two white eyes, 60 px wide, whose dark irises lie `aside` px from their middles, open or shut, and
    /// its Face Mesh landmarks.
    fn face(aside: f32, open: bool) -> (Vec<u8>, Vec<[f32; 3]>) {
        // Above and below the line between the corners, as an eye that looks straight ahead.
        let lid = |s: f32, below: bool| {
            let most = if !open {
                1.0
            } else if below {
                7.0
            } else {
                16.0
            };
            most * (1.0 - (s / 30.0).powi(2)).max(0.0)
        };
        let mut rgba = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let skin = 120.0 + 25.0 * (x * 0.35).sin() * (y * 0.3).cos();
                let eye = EYES.iter().find(|e| (x - *e).abs() < 30.0 && (y - LINE).abs() < lid(x - *e, y > LINE));
                let v = match eye {
                    Some(e) if (x - e - aside).hypot(y - IRIS) < 12.0 => 25.0,
                    Some(_) => 225.0,
                    None => skin,
                };
                rgba.extend([v as u8, v as u8, v as u8, 255]);
            }
        }
        // The rest of the face holds still, spread over the picture and flat towards the camera.
        let mut points: Vec<[f32; 3]> = (0..478)
            .map(|i| [200.0 + 60.0 * (i as f32 * 1.7).sin(), 170.0 + 60.0 * (i as f32 * 2.3).cos(), 0.0])
            .collect();
        for (i, at) in [(234, [100.0, 160.0]), (454, [300.0, 160.0]), (10, [200.0, 60.0]), (152, [200.0, 260.0])] {
            points[i] = [at[0], at[1], 0.0];
        }
        for (marks, x) in iris::EYE_LANDMARKS.iter().zip(EYES) {
            for (lids, side) in marks.lids.iter().zip([-1.0, 1.0]) {
                for (k, &i) in lids.iter().enumerate() {
                    let s = -30.0 + 7.5 * k as f32;
                    points[i] = [x + s, LINE + side * lid(s, side > 0.0), 0.0];
                }
            }
            points[marks.iris] = [x + aside, IRIS, 0.0];
            for (k, by) in [[12.0, 0.0], [0.0, -12.0], [-12.0, 0.0], [0.0, 12.0]].into_iter().enumerate() {
                points[marks.iris + 1 + k] = [x + aside + by[0], IRIS + by[1], 0.0];
            }
        }
        (rgba, points)
    }

    /// Two seconds at 30 fps of eyes that look `aside` px from their middles and blink once.
    fn take(aside: f32) -> Vec<(i64, EyeFrame)> {
        let mut before = None;
        let frames: Vec<Measured> = (0..60)
            .map(|i| {
                let (rgba, points) = face(aside, !(28..33).contains(&i));
                let picture = iris::Picture { rgba: &rgba, width: WIDTH, height: HEIGHT };
                let raw = Raw::of(picture, points, i % 6 == 0);
                let (measured, seen) = Measured::next(i * 33_333, picture, raw, before.as_ref());
                before = seen;
                measured
            })
            .collect();
        filter::filtered(&frames, 0..60, WIDTH as f64)
    }

    #[test]
    fn eyes_that_read_beside_the_lens_the_whole_take_turn_to_it_up_to_a_blink_and_right_after() {
        let reading = take(6.0);
        let open = |i: usize| !(26..35).contains(&i);
        let millimetres = 6.0 * IRIS_MM / 24.0;
        for (i, (_, f)) in reading.iter().enumerate().filter(|(i, _)| open(*i)) {
            assert!(f.shift < -0.7 * millimetres && f.shift > -1.4 * millimetres, "frame {i} moves {} mm", f.shift);
        }
        for (i, (_, f)) in take(0.0).iter().enumerate().filter(|(i, _)| open(*i)) {
            assert!(f.shift.abs() < 0.3, "frame {i} into the lens moves {} mm", f.shift);
        }
    }

    #[test]
    fn an_iris_moves_along_its_eye_in_the_upright_picture_and_leaves_white_behind() {
        let mut eyes = take(6.0)[10].1;
        // 5 px to the left, and no lift.
        (eyes.shift, eyes.lift) = (-5.0 * IRIS_MM / 24.0, 0.0);
        for rotation in [0, 90] {
            let (upright, _) = face(6.0, true);
            let (w, h) = if rotation == 90 { (HEIGHT, WIDTH) } else { (WIDTH, HEIGHT) };
            let place = |x: usize, y: usize| {
                let [u, v] =
                    texture_uv((x as f32 + 0.5) / WIDTH as f32, (y as f32 + 0.5) / HEIGHT as f32, rotation, false);
                ((v * h as f32) as usize * w + (u * w as f32) as usize) * 4
            };
            let mut data = vec![0u8; upright.len()];
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    data[place(x, y)..][..4].copy_from_slice(&upright[(y * WIDTH + x) * 4..][..4]);
                }
            }
            let frame = RgbaFrame {
                t_us: 0,
                width: w as u32,
                height: h as u32,
                data: Arc::new(data),
                transfer: Transfer::Sdr,
                texels: Texels::Rgba8,
            };
            let moved = correct(&frame, &eyes, rotation, false);
            let middle = |frame: &RgbaFrame| {
                let dark: Vec<f32> =
                    (110..170).filter(|&x| frame.data[place(x, IRIS as usize)] < 90).map(|x| x as f32 + 0.5).collect();
                dark.iter().sum::<f32>() / dark.len() as f32
            };
            let by = middle(&moved) - middle(&frame);
            assert!((by + 5.0).abs() < 0.8, "rotation {rotation}: the iris moved {by} px");
            // Where the iris was is white now, and the skin away from the lids is untouched.
            assert!(moved.data[place(157, IRIS as usize)] > 120, "{}", moved.data[place(157, IRIS as usize)]);
            for (x, y) in [(140, 98), (140, 132), (200, 120), (100, 120)] {
                assert_eq!(frame.data[place(x, y)], moved.data[place(x, y)]);
            }
        }
    }
}
