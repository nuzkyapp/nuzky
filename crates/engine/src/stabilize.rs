//! Stabilization: a shaky video plays as if the camera had moved smoothly, or stood on a tripod. How the camera moved
//! is measured once per file from the picture (`motion`) in the background and kept per file like person mattes
//! (`crate::matte`), in the same 2 s chunks of source time. Each chunk is measured from its own stretch of the file,
//! so it comes out the same whichever chunks were measured with it. The steady camera (`path`) is worked out from it
//! when the clip is drawn, so its strength, a trim or a split measures nothing again.
//!
//! The renderer moves the picture inside the clip's own frame, enlarged as little as covers it. Everything else about
//! the clip works on that steady picture: its crop, mask, keyframes, Follow, effects and speed. Clips that play one
//! stretch of a file on, as the parts of a split do, share one steady camera, so the picture does not jump between
//! them.

mod motion;
mod path;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};

use crate::audio::lock_cache;
use crate::effects::source_time;
use crate::matte::{
    CHUNK_US, WHOLE_CLIP, chunk_of, remove_others, runs_of, shown_chunks, shown_span, unmade, upright_pixels,
};
use crate::media::{VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, Clip, ClipContent, Flips, Project, Stabilize, Track};
use crate::retime::NEAR_US;
use motion::{Camera, Moved, Picture, Similar};

/// Raised whenever the motion is measured differently, so measurements made before are made again.
pub const MOTION_VERSION: &str = "s1";
/// Measured before a chunk, so its corners are known by its first frame whichever chunks ran with it.
const CONTEXT_US: i64 = 500_000;
const MAGIC: &[u8; 4] = b"NZS1";
/// Most frames a chunk can hold: 2 s at 240 fps, with room for odd timestamps.
const MAX_FRAMES: usize = 1024;
/// Chunks a renderer keeps read, over an hour of them at about 7 kB each.
const KEPT_CHUNKS: usize = 2048;
/// Steady cameras a renderer keeps.
const KEPT_PATHS: usize = 16;
const RECORD: usize = 8 + 4 * 8 + 1;

fn chunk_path(dir: &Path, key: &str, chunk: i64) -> PathBuf {
    dir.join("motion").join(format!("{key}.{chunk}.{MOTION_VERSION}.bin"))
}

fn of(content: &ClipContent) -> Stabilize {
    match content {
        ClipContent::Media { stabilize, .. } => *stabilize,
        _ => Stabilize::None,
    }
}

pub(crate) fn is_on(clip: &Clip) -> bool {
    !of(&clip.content).is_none()
}

/// Each video file a drawn stabilized clip shows, with the chunks of it that clips show.
pub fn needed(project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    shown_chunks(project, |clip, asset| {
        let steadied = asset.kind == AssetKind::Video && !of(&clip.content).is_none();
        if steadied { WHOLE_CLIP.to_vec() } else { Vec::new() }
    })
}

/// What `needed` asks for that is not measured yet.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    unmade(needed(project), |_, key, c| chunk_path(cache_dir, key, c))
}

/// A chunk being measured.
struct Measuring {
    chunk: i64,
    camera: Camera,
    frames: Vec<(i64, Moved)>,
}

/// Measures the `chunks` of `asset`'s camera motion that are not measured yet, from the file itself. Other callers for
/// the same file wait for this one. An error from `progress` stops it and leaves no unfinished chunk.
pub fn prepare(
    cache_dir: &Path,
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let _lock = lock_cache(&cache_dir.join("motion").join(&key), &mut |p| progress(p))?;
    let todo: Vec<i64> = chunks.iter().copied().filter(|&c| !chunk_path(cache_dir, &key, c).exists()).collect();
    if todo.is_empty() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open_to_read(Path::new(&asset.path))?;
    let runs = runs_of(todo);
    let (w, h) = decoder.source_size();
    let scale = (motion::LONG_SIDE as f32 / w.max(h).max(1) as f32).min(1.0);
    let size = ((w as f32 * scale).round().max(2.0) as u32, (h as f32 * scale).round().max(2.0) as u32);
    let (upright, shown) = upright_pixels(size, asset);
    let length = |(first, last): &(i64, i64)| (last - first + 1) * CHUNK_US + CONTEXT_US;
    let total = runs.iter().map(length).sum::<i64>().max(1);
    let mut before = 0;
    for run in runs {
        let (first, last) = run;
        let (start, end) = ((first * CHUNK_US - CONTEXT_US).max(0), (last + 1) * CHUNK_US);
        decoder.seek(start)?;
        let mut open: Vec<Measuring> = Vec::new();
        let mut next = first;
        // A decoder shows the last of frames at one time, so a frame counts once a later one is there.
        let mut waiting: Option<(i64, Arc<Picture>)> = None;
        loop {
            let decoded = match decoder.next_frame()? {
                Some((t, _)) if t < start || waiting.as_ref().is_some_and(|(w, _)| t < *w) => continue,
                Some((t, frame)) => {
                    let rgba = decoder.convert(&frame, t, size.0, size.1)?;
                    Some((t, Arc::new(Picture::new(&rgba.data, &shown, upright))))
                }
                None => None,
            };
            if let (Some((t, _)), Some((w, _))) = (&decoded, &waiting)
                && t == w
            {
                waiting = decoded;
                continue;
            }
            let ended = decoded.as_ref().is_none_or(|(t, _)| *t >= end);
            if let Some((t, picture)) = std::mem::replace(&mut waiting, decoded) {
                while next <= last && t >= next * CHUNK_US - CONTEXT_US {
                    open.push(Measuring { chunk: next, camera: Camera::new(upright), frames: Vec::new() });
                    next += 1;
                }
                while open.first().is_some_and(|m| t >= (m.chunk + 1) * CHUNK_US) {
                    write_chunk(cache_dir, &key, open.remove(0))?;
                }
                for m in &mut open {
                    // Of the frames before a chunk, the last shows at its start.
                    if t < m.chunk * CHUNK_US {
                        m.frames.clear();
                    }
                    m.camera.add(t, picture.clone(), &mut m.frames);
                }
                progress(((before + (t - start).clamp(0, end - start)) as f64 / total as f64) as f32)?;
            }
            if ended {
                break;
            }
        }
        for m in open {
            write_chunk(cache_dir, &key, m)?;
        }
        // Chunks past the last frame are written empty, so nothing waits for them again.
        for chunk in next..=last {
            write_chunk(cache_dir, &key, Measuring { chunk, camera: Camera::new(upright), frames: Vec::new() })?;
        }
        before += length(&run);
    }
    Ok(())
}

fn write_chunk(cache_dir: &Path, key: &str, measured: Measuring) -> Result<()> {
    let path = chunk_path(cache_dir, key, measured.chunk);
    anyhow::ensure!(measured.frames.len() <= MAX_FRAMES, "Too many frames in 2 s: {}", measured.frames.len());
    let mut bytes = Vec::from(&MAGIC[..]);
    bytes.extend((measured.frames.len() as u32).to_le_bytes());
    for (t, Moved { by, cut }) in &measured.frames {
        bytes.extend(t.to_le_bytes());
        for v in [by.a[0], by.a[1], by.b[0], by.b[1]] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.push(*cut as u8);
    }
    crate::replace::write_whole(&path, &bytes).context("CACHE_UNAVAILABLE: writing the measured camera motion")?;
    remove_others(&path);
    Ok(())
}

/// A chunk as read back; a damaged file reads as missing and is removed, so it is measured again.
fn read_chunk(path: &Path) -> Option<Vec<(i64, Moved)>> {
    let bytes = std::fs::read(path).ok()?;
    let count = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    if bytes.get(..4)? != MAGIC || count > MAX_FRAMES || bytes.len() != 8 + count * RECORD {
        return None;
    }
    let frames: Vec<(i64, Moved)> = bytes[8..]
        .as_chunks::<RECORD>()
        .0
        .iter()
        .map(|record| {
            let t = i64::from_le_bytes(record[..8].try_into().unwrap());
            let v: Vec<f64> = record[8..40].as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b)).collect();
            (t, Moved { by: Similar { a: [v[0], v[1]], b: [v[2], v[3]] }, cut: record[40] != 0 })
        })
        .collect();
    let sound = |m: &Moved| {
        let size = m.by.a[0].hypot(m.by.a[1]);
        size.is_finite() && (0.2..5.0).contains(&size) && m.by.b.iter().all(|v| v.abs() < 10.0)
    };
    (frames.iter().all(|(_, m)| sound(m)) && frames.is_sorted_by_key(|(t, _)| *t)).then_some(frames)
}

/// The steady camera of one stretch of a file, by the time of its frames.
#[derive(Debug)]
pub(crate) struct Route {
    times: Vec<i64>,
    camera: path::Steady,
    size: [f64; 2],
}

/// Where a point of the steady upright picture is taken from in the recorded one, both with sides from 0 to 1: `u`
/// becomes `0 u + 1 v + 2`, `v` becomes `3 u + 4 v + 5`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warp(pub(crate) [f32; 6]);

impl Warp {
    /// Where a point of the recorded picture shows in the steady one.
    pub fn shown(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        let (u, v) = (u - m[2], v - m[5]);
        let det = m[0] * m[4] - m[1] * m[3];
        [(m[4] * u - m[1] * v) / det, (m[0] * v - m[3] * u) / det]
    }

    /// How much larger the steady picture shows things than the recorded one.
    pub fn zoom(&self) -> f32 {
        let m = &self.0;
        (m[0] * m[4] - m[1] * m[3]).abs().max(1e-6).sqrt().recip()
    }

    /// Where a point of the steady picture was in the recorded one.
    pub fn recorded(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        [m[0] * u + m[1] * v + m[2], m[3] * u + m[4] * v + m[5]]
    }

    /// The same camera on the picture mirrored by `flips`, both pictures mirrored alike.
    pub fn flipped(self, [horizontal, vertical]: Flips) -> Warp {
        let m = self.0;
        let [(sx, tx), (sy, ty)] = [horizontal, vertical].map(|flip| if flip { (-1.0, 1.0) } else { (1.0, 0.0) });
        Warp([
            m[0],
            sx * sy * m[1],
            sx * (m[0] * tx + m[1] * ty + m[2]) + tx,
            sx * sy * m[3],
            m[4],
            sy * (m[3] * tx + m[4] * ty + m[5]) + ty,
        ])
    }
}

impl Route {
    fn warp(&self, t_us: i64) -> Option<Warp> {
        let i = self.times.partition_point(|t| *t <= t_us + NEAR_US).saturating_sub(1);
        let by = self.camera.warps.get(i)?;
        let ([w, h], [c, s], [x, y]) = (self.size, by.a, by.b);
        let m = [c, -s * h / w, 0.5 + x / w - (c - s * h / w) / 2.0, s * w / h, c, 0.5 + y / h - (s * w / h + c) / 2.0];
        Some(Warp(m.map(|v| v as f32)))
    }
}

/// What stabilizing a clip came to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stabilized {
    /// How much the picture is enlarged so no edge shows, 1 for not at all.
    pub zoom: f32,
    /// Whether it stands still, as asked for with `tripod`; `false` where the camera moved too far for it and moves
    /// smoothly instead.
    pub still: bool,
    /// How much the picture jerks from frame to frame as recorded and stabilized, in thousandths of its longer side.
    pub shake_before: f32,
    pub shake_after: f32,
}

/// What a renderer finds for a stabilized clip.
pub(crate) enum Found {
    Steady(Arc<Route>),
    /// The camera motion of its stretch is not all measured yet.
    Missing,
}

/// The steady cameras of clips, read from the measurements in a cache folder.
pub struct Cameras {
    dir: PathBuf,
    chunks: HashMap<PathBuf, Arc<Vec<(i64, Moved)>>>,
    paths: HashMap<(String, i64, i64, String), Arc<Route>>,
}

impl Cameras {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, chunks: HashMap::new(), paths: HashMap::new() }
    }

    /// The steady camera of `clip`; `None` for a clip that is not stabilized.
    pub(crate) fn find(&mut self, project: &Project, clip: &Clip) -> Option<Found> {
        let how = of(&clip.content);
        let asset = project.clip_asset(clip).filter(|a| a.kind == AssetKind::Video && a.width > 0 && a.height > 0)?;
        if how.is_none() {
            return None;
        }
        let (from, to) = stretch(project, clip, asset)?;
        let source = file_key(&asset.path);
        let key = (source.clone(), from, to, format!("{how:?}"));
        if let Some(path) = self.paths.get(&key) {
            return Some(Found::Steady(path.clone()));
        }
        let files: Vec<PathBuf> = (chunk_of(from)..=chunk_of(to)).map(|c| chunk_path(&self.dir, &source, c)).collect();
        // Checked before anything is read, from the end, which is measured last: while a long take is measured, every
        // frame would read all of it done so far.
        if files.iter().rev().any(|f| !self.chunks.contains_key(f) && !f.exists()) {
            return Some(Found::Missing);
        }
        if self.chunks.len() + files.len() > KEPT_CHUNKS {
            self.chunks.clear();
        }
        let mut frames: Vec<(i64, Moved)> = Vec::new();
        for file in files {
            let chunk = match self.chunks.get(&file) {
                Some(chunk) => chunk.clone(),
                None => {
                    let Some(chunk) = read_chunk(&file) else {
                        std::fs::remove_file(&file).ok();
                        return Some(Found::Missing);
                    };
                    let chunk = Arc::new(chunk);
                    self.chunks.insert(file, chunk.clone());
                    chunk
                }
            };
            let last = frames.last().map_or(i64::MIN, |(t, _)| *t);
            frames.extend(chunk.iter().filter(|(t, _)| *t > last));
        }
        let first = frames.partition_point(|(t, _)| *t <= from).saturating_sub(1);
        let end = frames.partition_point(|(t, _)| *t <= to).max(first);
        let long = asset.width.max(asset.height) as f64;
        let size = [asset.width as f64 / long, asset.height as f64 / long];
        let timed: Vec<(f64, Moved)> = frames[first..end].iter().map(|(t, m)| (*t as f64 / 1e6, *m)).collect();
        let path = Arc::new(Route {
            times: frames[first..end].iter().map(|(t, _)| *t).collect(),
            camera: path::steady(&timed, size.map(|v| v / 2.0), how),
            size,
        });
        if self.paths.len() >= KEPT_PATHS {
            self.paths.clear();
        }
        self.paths.insert(key, path.clone());
        Some(Found::Steady(path))
    }

    /// Where the picture of `clip` is taken from at `t_us` of its file; `None` when it shows as recorded, as it does
    /// until its camera motion is measured.
    pub fn warp(&mut self, project: &Project, clip: &Clip, t_us: i64) -> Option<Warp> {
        match self.find(project, clip)? {
            Found::Steady(path) => path.warp(t_us),
            Found::Missing => None,
        }
    }

    /// What stabilizing `clip` came to; `None` when it is not stabilized or not measured yet.
    pub fn result(&mut self, project: &Project, clip: &Clip) -> Option<Stabilized> {
        match self.find(project, clip)? {
            Found::Steady(path) => {
                let [before, after] = path.camera.shake;
                let camera = &path.camera;
                Some(Stabilized {
                    zoom: camera.zoom as f32,
                    still: camera.still,
                    shake_before: (before * 1e3) as f32,
                    shake_after: (after * 1e3) as f32,
                })
            }
            Found::Missing => None,
        }
    }
}

impl Found {
    pub(crate) fn zoom(&self) -> f32 {
        match self {
            Found::Steady(path) => path.camera.zoom as f32,
            Found::Missing => 1.0,
        }
    }

    pub(crate) fn warp(&self, t_us: i64) -> Option<Warp> {
        match self {
            Found::Steady(path) => path.warp(t_us),
            Found::Missing => None,
        }
    }
}

/// The part of the file played without a break around `clip`: its own, and that of the clips beside it that play it on
/// stabilized the same way, at any speed, as a split, a speed change of one part or a freeze frame leaves them.
fn stretch(project: &Project, clip: &Clip, asset: &Asset) -> Option<(i64, i64)> {
    let on = |track: &&Track| track.clips.iter().any(|c| c.id == clip.id);
    let Some(track) = project.tracks.iter().find(on) else {
        return Some(shown_span(std::slice::from_ref(clip), 0, asset, false));
    };
    let index = track.clips.iter().position(|c| c.id == clip.id)?;
    let main = track.id == crate::edit::MAIN_TRACK;
    let frame = 1.5e6 / if asset.fps > 1.0 { asset.fps } else { 30.0 };
    let goes_on = |a: &Clip, b: &Clip| {
        let same = match (&a.content, &b.content) {
            (ClipContent::Media { asset_id: x, .. }, ClipContent::Media { asset_id: y, .. }) => x == y,
            _ => false,
        };
        same && of(&a.content) == of(&b.content)
            && a.end_us() == b.start_us
            && (source_time(a, a.end_us()) - source_time(b, b.start_us)).abs() as f64 <= frame
    };
    let (mut first, mut last) = (index, index);
    while first > 0 && goes_on(&track.clips[first - 1], &track.clips[first]) {
        first -= 1;
    }
    while last + 1 < track.clips.len() && goes_on(&track.clips[last], &track.clips[last + 1]) {
        last += 1;
    }
    (first..=last).map(|i| shown_span(&track.clips, i, asset, main)).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The camera's motion was once taken out of a flipped picture the wrong way round, so it shook twice as much.
    #[test]
    fn a_flipped_picture_is_steadied_as_the_recorded_one_seen_in_a_mirror() {
        let warp = Warp([0.98, 0.03, 0.02, -0.04, 0.97, 0.05]);
        for flips in [[true, false], [false, true], [true, true]] {
            let mirror = |[u, v]: [f32; 2]| [if flips[0] { 1.0 - u } else { u }, if flips[1] { 1.0 - v } else { v }];
            for at in [[0.1, 0.2], [0.8, 0.35], [1.0, 0.0]] {
                let (flipped, seen) = (warp.flipped(flips).recorded(at), mirror(warp.recorded(mirror(at))));
                assert!(
                    flipped.iter().zip(seen).all(|(a, b)| (a - b).abs() < 1e-5),
                    "{flips:?}: {flipped:?}, not {seen:?}"
                );
            }
        }
    }
}
