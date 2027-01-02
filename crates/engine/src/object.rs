//! Objects cut out of clips (`model::Cutout`): the outline of the marked object in every frame as 8-bit alpha, kept as
//! the person's is (`crate::matte`) in chunks of 2 s of the file's time, which the preview and the export both read.
//!
//! An object is marked in one frame or several, and every other frame follows the nearest of them, forwards or
//! backwards in time. So the outlines of a track, from one mark in one direction, depend on that mark alone: marking
//! another frame to correct them makes only the frames nearer to it again, and undoing that finds the ones before still
//! there. A track is made outwards from its mark, as each frame follows those before it; what the model remembers is
//! kept beside its last chunk, so stopping loses at most a chunk. Making them needs a model, which this crate does not
//! run (`nuzky_vision::object`).

use std::collections::{BTreeSet, HashMap};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};

use crate::effects::source_time;
use crate::gpu::Image;
use crate::matte::{
    CHUNK_US, Chunk, LONG_SIDE, WHOLE_CLIP, chunk_of, encoded, matte_size, shown_chunks, upright_pixels, write_chunk,
};
use crate::media::{DecodedFrame, VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, Clip, ClipContent, Cutout, CutoutMark, Project, TrackKind};
use crate::render::{settled, visible_clips};

/// Raised whenever outlines are made differently, so ones made before are made again.
pub const OBJECT_VERSION: &str = "o1";
const MAGIC: &[u8; 4] = b"NZO1";
/// Chunks a renderer keeps read.
const KEPT_CHUNKS: usize = 8;

/// How the model saw the object in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Seen {
    /// Hidden behind something, or out of the picture.
    Gone = 0,
    Unsure = 1,
    Sure = 2,
}

impl Seen {
    fn of(byte: u8) -> Self {
        match byte {
            0 => Seen::Gone,
            1 => Seen::Unsure,
            _ => Seen::Sure,
        }
    }
}

pub fn cutout_of(clip: &Clip) -> &Cutout {
    match &clip.content {
        ClipContent::Media { cutout, .. } => cutout,
        _ => &Cutout::None,
    }
}

/// The marks of a clip's object, none without one.
pub fn marks_of(clip: &Clip) -> &[CutoutMark] {
    match cutout_of(clip) {
        Cutout::Object { marks, .. } => marks,
        Cutout::None => &[],
    }
}

/// The cutout with `mark`, in place of the one in the same frame if it has one.
pub fn with_mark(cutout: &Cutout, mark: CutoutMark, near_us: i64) -> Cutout {
    let (mut marks, remove) = match cutout {
        Cutout::Object { marks, remove } => (marks.clone(), *remove),
        Cutout::None => (Vec::new(), false),
    };
    marks.retain(|m| (m.at_us - mark.at_us).abs() > near_us);
    marks.insert(marks.partition_point(|m| m.at_us < mark.at_us), mark);
    Cutout::Object { marks, remove }
}

/// Two times closer than this are one frame of the file.
pub fn near_us(asset: &Asset) -> i64 {
    if asset.fps > 0.0 { (0.5e6 / asset.fps) as i64 } else { 0 }
}

/// The mark a frame follows and whether back in time from it; `None` where the object is marked as not in the picture.
/// Two marks with the object share the frames between them; one without it leaves them all to the other.
pub fn followed(marks: &[CutoutMark], at_us: i64) -> Option<(usize, bool)> {
    let next = marks.partition_point(|m| m.at_us <= at_us);
    let there = |i: usize| marks.get(i).is_some_and(|m| !m.add.is_empty());
    let before = next.checked_sub(1);
    match before {
        // A mark that the object is gone holds in its own frame.
        Some(i) if !there(i) => (there(next) && at_us > marks[i].at_us).then_some((next, true)),
        Some(i) => {
            let middle = there(next).then(|| marks[i].at_us + (marks[next].at_us - marks[i].at_us) / 2);
            Some(if middle.is_some_and(|m| at_us >= m) { (next, true) } else { (i, false) })
        }
        None => there(next).then_some((next, true)),
    }
}

/// The outlines that follow one mark of a file in one direction.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub mark: CutoutMark,
    pub backward: bool,
    /// The chunk farthest from the mark that a clip shows.
    pub to: i64,
}

impl Track {
    /// The chunks from the mark outwards.
    pub fn chunks(&self) -> Vec<i64> {
        let from = chunk_of(self.mark.at_us);
        if self.backward { (self.to..=from).rev().collect() } else { (from..=self.to).collect() }
    }

    fn name(&self, asset: &Asset) -> String {
        track_name(asset, &self.mark, self.backward)
    }

    fn left(&self, cache_dir: &Path, asset: &Asset) -> usize {
        let (key, name) = (file_key(&asset.path), self.name(asset));
        self.chunks().iter().filter(|&&c| !chunk_path(cache_dir, &key, &name, c).exists()).count()
    }
}

/// Names a track by what its outlines depend on besides the file: the mark, the way the picture is turned, as the points
/// lie in the upright one, and the direction.
fn track_name(asset: &Asset, mark: &CutoutMark, backward: bool) -> String {
    let points = |points: &[[f32; 2]]| {
        let bits = points.iter().flatten().flat_map(|v| v.to_bits().to_le_bytes());
        (points.len() as u32).to_le_bytes().into_iter().chain(bits).collect::<Vec<u8>>()
    };
    let mut told = Vec::from(mark.at_us.to_le_bytes());
    told.extend(asset.rotation.to_le_bytes());
    told.push(asset.mirror as u8);
    told.extend(points(&mark.add));
    told.extend(points(&mark.remove));
    let hash = told
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}{}", if backward { 'b' } else { 'f' })
}

/// `<size>-<time>-<path hash>.<track><chunk>.<version>.bin`, after the file as it is now, so `remove_others` finds the
/// ones made for an earlier state of it.
fn chunk_path(dir: &Path, key: &str, track: &str, chunk: i64) -> PathBuf {
    dir.join("object").join(format!("{key}.{track}{chunk}.{OBJECT_VERSION}.bin"))
}

/// The outline in the marked frame alone, made before the track, for whoever looks at that frame first.
fn marked_path(dir: &Path, key: &str, track: &str) -> PathBuf {
    dir.join("object").join(format!("{key}.{track}at.{OBJECT_VERSION}.bin"))
}

/// What the model remembers at the end of a track's last chunk.
pub fn memory_path(dir: &Path, asset: &Asset, track: &Track) -> PathBuf {
    let (key, name) = (file_key(&asset.path), track.name(asset));
    dir.join("object").join(format!("{key}.{name}memory.{OBJECT_VERSION}.bin"))
}

/// The tracks each file's drawn clips show, one clip's cutout after another's.
pub fn needed(project: &Project) -> Vec<(Asset, Vec<Track>)> {
    let mut files: Vec<(Asset, Vec<Track>)> = Vec::new();
    let mut seen: Vec<(&str, &[CutoutMark])> = Vec::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        let (marks, ClipContent::Media { asset_id, .. }) = (marks_of(clip), &clip.content) else { continue };
        if marks.is_empty() || seen.contains(&(asset_id.as_str(), marks)) {
            continue;
        }
        seen.push((asset_id, marks));
        // The parts of a split clip share its marks, and so their outlines.
        let same = |other: &Clip, _: &Asset| {
            let shares = matches!(&other.content, ClipContent::Media { asset_id: id, .. } if id == asset_id);
            if shares && marks_of(other) == marks { WHOLE_CLIP.to_vec() } else { Vec::new() }
        };
        for (asset, chunks) in shown_chunks(project, same) {
            let tracks = tracks(marks, &chunks);
            match files.iter_mut().find(|(a, _)| a.path == asset.path) {
                Some((_, all)) => tracks.into_iter().for_each(|t| match all.iter_mut().find(|o| same_track(o, &t)) {
                    Some(other) if t.backward => other.to = other.to.min(t.to),
                    Some(other) => other.to = other.to.max(t.to),
                    None => all.push(t),
                }),
                None => files.push((asset, tracks)),
            }
        }
    }
    files
}

fn same_track(a: &Track, b: &Track) -> bool {
    a.backward == b.backward && a.mark == b.mark
}

/// Whether following `track` of the file at `path` as far as it goes is still of use to `project`: another mark may have
/// taken over some of its frames, or all.
pub fn wanted(project: &Project, path: &str, track: &Track) -> bool {
    let files = needed(project);
    let tracks = files.iter().filter(|(asset, _)| asset.path == path).flat_map(|(_, tracks)| tracks);
    tracks.filter(|t| same_track(t, track)).any(|t| if t.backward { t.to <= track.to } else { t.to >= track.to })
}

/// The tracks that `chunks` of a file show.
fn tracks(marks: &[CutoutMark], chunks: &BTreeSet<i64>) -> Vec<Track> {
    let mut found: Vec<Track> = Vec::new();
    for &chunk in chunks {
        // Who a frame follows changes only at a mark and half way between two.
        let (start, end) = (chunk * CHUNK_US, (chunk + 1) * CHUNK_US - 1);
        let turns = marks.iter().map(|m| m.at_us);
        let middles = marks.windows(2).map(|m| m[0].at_us + (m[1].at_us - m[0].at_us) / 2);
        let within = turns.chain(middles).flat_map(|t| [t - 1, t, t + 1]).filter(|t| (start..=end).contains(t));
        for at in within.chain([start, end]) {
            let Some((mark, backward)) = followed(marks, at) else { continue };
            let track = Track { mark: marks[mark].clone(), backward, to: chunk };
            match found.iter_mut().find(|t| same_track(t, &track)) {
                Some(t) if backward => t.to = t.to.min(chunk),
                Some(t) => t.to = t.to.max(chunk),
                None => found.push(track),
            }
        }
    }
    found
}

/// The project with the object of the clip `clip_id` alone, so nothing else counts as missing.
pub fn only(project: &Project, clip_id: &str) -> Project {
    let mut one = project.clone();
    for clip in one.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.id != clip_id) {
        if let ClipContent::Media { cutout, .. } = &mut clip.content {
            *cutout = Cutout::None;
        }
    }
    one
}

/// What `needed` asks for that is not made yet.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, Vec<Track>)> {
    let mut files = needed(project);
    for (asset, tracks) in &mut files {
        tracks.retain(|t| t.left(cache_dir, asset) > 0);
    }
    files.retain(|(_, tracks)| !tracks.is_empty());
    files
}

/// How many chunks of `tracks` are not made yet.
pub fn chunks_left(cache_dir: &Path, asset: &Asset, tracks: &[Track]) -> usize {
    tracks.iter().map(|t| t.left(cache_dir, asset)).sum()
}

/// The tracks the timeline's frames at `times` show, as far as they show them, that are not made yet; the frame a mark
/// lies in needs only the outline there.
pub fn missing_at(cache_dir: &Path, project: &Project, times: &[i64]) -> Vec<(Asset, Vec<Track>)> {
    let times: Vec<i64> = times.iter().map(|&t| settled(project, t)).collect();
    let mut files: Vec<(Asset, Vec<Track>)> = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
        for (t, clip) in times.iter().flat_map(|&t| visible_clips(track, t).map(move |v| (t, v.clip))) {
            let marks = marks_of(clip);
            let Some(asset) = project.clip_asset(clip).filter(|_| !marks.is_empty()) else { continue };
            let at = shown_at(clip, asset, t);
            let Some((mark, backward)) = followed(marks, at) else { continue };
            let track = Track { mark: marks[mark].clone(), backward, to: chunk_of(at) };
            let (key, name) = (file_key(&asset.path), track.name(asset));
            let marked = marked_at(asset, &marks[mark], at) && marked_path(cache_dir, &key, &name).exists();
            if marked || chunk_path(cache_dir, &key, &name, track.to).exists() {
                continue;
            }
            match files.iter_mut().find(|(a, _)| a.path == asset.path) {
                Some((_, tracks)) => tracks.push(track),
                None => files.push((asset.clone(), vec![track])),
            }
        }
    }
    files
}

/// Whether the file's time `at_us` shows the frame of a mark.
fn marked_at(asset: &Asset, mark: &CutoutMark, at_us: i64) -> bool {
    (mark.at_us - at_us).abs() <= near_us(asset)
}

/// The time in the file of `clip` that shows at `t_us` of the timeline.
pub fn shown_at(clip: &Clip, asset: &Asset, t_us: i64) -> i64 {
    if asset.kind == AssetKind::Image { 0 } else { source_time(clip, t_us).clamp(0, (asset.duration_us - 1).max(0)) }
}

/// The outlines of one frame, before they are written.
pub struct Outline {
    pub t_us: i64,
    /// As stored in the file, at the size of its mattes.
    pub alpha: Vec<u8>,
    pub seen: Seen,
}

/// Writes the chunks of a track, whose frames come from the mark outwards.
pub struct Writer<'a> {
    dir: &'a Path,
    key: String,
    track: String,
    backward: bool,
    size: (u32, u32),
    current: i64,
    /// The frames of the current chunk so far, by time.
    frames: Vec<(i64, Vec<u8>, Seen)>,
}

impl<'a> Writer<'a> {
    /// Starts at chunk `from`: that of the mark, or the one after the last made.
    pub fn new(cache_dir: &'a Path, asset: &Asset, track: &Track, size: (u32, u32), from: i64) -> Result<Self> {
        std::fs::create_dir_all(cache_dir.join("object")).context("CACHE_UNAVAILABLE: writing the object's outline")?;
        Ok(Self {
            dir: cache_dir,
            key: file_key(&asset.path),
            track: track.name(asset),
            backward: track.backward,
            size,
            current: from,
            frames: Vec::new(),
        })
    }

    pub fn current(&self) -> i64 {
        self.current
    }

    /// Writes the outline of the marked frame alone.
    pub fn marked(&self, outline: &Outline) -> Result<()> {
        let png = encoded(&outline.alpha, self.size)?;
        self.write(&marked_path(self.dir, &self.key, &self.track), &[(outline.t_us, png, outline.seen)])
    }

    /// Takes the next frame of the track; true once it finished a chunk.
    pub fn add(&mut self, outline: &Outline) -> Result<bool> {
        let (chunk, png) = (chunk_of(outline.t_us), encoded(&outline.alpha, self.size)?);
        let frame = (outline.t_us, png, outline.seen);
        let mut finished = false;
        if self.backward {
            if chunk > self.current {
                return Ok(false);
            }
            self.frames.insert(0, frame);
            // The frame shown at the start of the chunk came with this one.
            while chunk < self.current {
                self.write_current()?;
                self.frames.truncate(1);
                self.current -= 1;
                finished = true;
            }
        } else {
            while chunk > self.current {
                self.write_current()?;
                // The last frame still shows at the start of the next chunk.
                self.frames.drain(..self.frames.len().saturating_sub(1));
                self.current += 1;
                finished = true;
            }
            if chunk < self.current {
                self.frames.clear();
            }
            self.frames.push(frame);
        }
        Ok(finished)
    }

    /// Writes what is left up to chunk `to` once the file has no more frames, so nothing waits for them.
    pub fn finish(&mut self, to: i64) -> Result<()> {
        while if self.backward { self.current >= to } else { self.current <= to } {
            self.write_current()?;
            self.current += if self.backward { -1 } else { 1 };
        }
        Ok(())
    }

    fn write_current(&self) -> Result<()> {
        self.write(&chunk_path(self.dir, &self.key, &self.track, self.current), &self.frames)
    }

    fn write(&self, path: &Path, frames: &[(i64, Vec<u8>, Seen)]) -> Result<()> {
        let pictures: Vec<(i64, &[u8])> = frames.iter().map(|(t, png, _)| (*t, &png[..])).collect();
        let seen: Vec<u8> = frames.iter().map(|(_, _, seen)| *seen as u8).collect();
        write_chunk(path, MAGIC, self.size, &pictures, &seen).context("Writing the object's outline")
    }
}

/// Held while the outlines of a file are made, so the app and an agent that follow one object share the work: the second
/// finds the chunks of the first there. An error from `progress`, asked while it waits, ends the wait.
pub fn lock(cache_dir: &Path, asset: &Asset, progress: &mut dyn FnMut(f32) -> Result<()>) -> Result<std::fs::File> {
    crate::audio::lock_cache(&cache_dir.join("object").join(file_key(&asset.path)), &mut |p| progress(p))
}

/// The time a track may stop at: the end of its last chunk, or on the way back the frame shown at its start.
pub fn past(track: &Track, t_us: i64) -> bool {
    if track.backward { t_us <= track.to * CHUNK_US } else { chunk_of(t_us) > track.to }
}

/// The first chunk of a track that is not made yet, none when all are.
pub fn next_chunk(cache_dir: &Path, asset: &Asset, track: &Track) -> Option<i64> {
    let (key, name) = (file_key(&asset.path), track.name(asset));
    track.chunks().into_iter().find(|&c| !chunk_path(cache_dir, &key, &name, c).exists())
}

/// Outlines as the renderer reads them, keeping the chunks it read last.
pub struct Objects {
    dir: PathBuf,
    chunks: HashMap<PathBuf, Arc<Chunk>>,
    /// The last outlines given, by file, frame and whether the object is taken out, so a paused frame drawn again
    /// uploads nothing new.
    last: HashMap<(PathBuf, i64, bool), Image>,
}

/// What a clip shows of its object in one frame.
pub enum Shown {
    /// White RGBA with what the clip keeps in alpha, as stored in the file.
    Kept(Image),
    /// The object is not in the picture: nothing of it stays, or all of it when the object is taken out.
    Gone,
    Missing,
}

impl Objects {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, chunks: HashMap::new(), last: HashMap::new() }
    }

    /// What the frame of `asset` the decoder gave at `t_us` for the file's time `at_us` keeps under `cutout`.
    pub fn shown(&mut self, asset: &Asset, cutout: &Cutout, at_us: i64, t_us: i64) -> Shown {
        let Cutout::Object { marks, remove } = cutout else { return Shown::Missing };
        let Some((mark, backward)) = followed(marks, at_us) else { return Shown::Gone };
        let (key, name) = (file_key(&asset.path), track_name(asset, &marks[mark], backward));
        let mut places = vec![chunk_path(&self.dir, &key, &name, chunk_of(at_us))];
        if chunk_of(t_us) != chunk_of(at_us) {
            places.push(chunk_path(&self.dir, &key, &name, chunk_of(t_us)));
        }
        if marked_at(asset, &marks[mark], at_us) {
            places.push(marked_path(&self.dir, &key, &name));
        }
        places.into_iter().find_map(|path| self.read(path, t_us, *remove)).map_or(Shown::Missing, Shown::Kept)
    }

    /// The object's own outline in a frame, whichever way the clip uses it, when it is made.
    pub fn outline(&mut self, asset: &Asset, marks: &[CutoutMark], at_us: i64) -> Option<Image> {
        let whole = Cutout::Object { marks: marks.to_vec(), remove: false };
        match self.shown(asset, &whole, at_us, at_us) {
            Shown::Kept(image) => Some(image),
            Shown::Gone | Shown::Missing => None,
        }
    }

    fn read(&mut self, path: PathBuf, t_us: i64, remove: bool) -> Option<Image> {
        let last = (path.clone(), t_us, remove);
        if let Some(image) = self.last.get(&last) {
            return Some(image.clone());
        }
        if self.chunks.len() > KEPT_CHUNKS {
            self.chunks.clear();
        }
        let chunk = match self.chunks.get(&path) {
            Some(chunk) => chunk.clone(),
            None => {
                let chunk = Arc::new(Chunk::read(&path, MAGIC)?);
                self.chunks.insert(path, chunk.clone());
                chunk
            }
        };
        let image = chunk.alpha(t_us, false).or_else(|| chunk.first())?;
        let image = if remove { without(&image) } else { image };
        if self.last.len() > KEPT_CHUNKS {
            self.last.clear();
        }
        self.last.insert(last, image.clone());
        Some(image)
    }
}

/// White RGBA whose alpha is what `image` leaves out.
pub fn without(image: &Image) -> Image {
    let data = image.data.as_chunks::<4>().0.iter().flat_map(|p| [255, 255, 255, 255 - p[3]]).collect();
    Image::new(image.width, image.height, Arc::new(data))
}

/// The alpha of `a` where `b` lets it through; `a` when they are not of one size.
pub(crate) fn both(a: &Image, b: &Image) -> Image {
    if (a.width, a.height) != (b.width, b.height) {
        return a.clone();
    }
    let pairs = a.data.as_chunks::<4>().0.iter().zip(b.data.as_chunks::<4>().0);
    let data = pairs.flat_map(|(a, b)| [255, 255, 255, (a[3] as u16 * b[3] as u16 / 255) as u8]).collect();
    Image::new(a.width, a.height, Arc::new(data))
}

/// The times of a chunk's frames with how the object was seen in them, read without the outlines.
fn seen_in(path: &Path) -> Option<Vec<(i64, Seen)>> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0; 16];
    file.read_exact(&mut head).ok()?;
    let count = u32::from_le_bytes(head[12..].try_into().ok()?) as usize;
    if head[..4] != *MAGIC || count > crate::matte::MAX_FRAMES {
        return None;
    }
    let mut table = vec![0; count * 12];
    file.read_exact(&mut table).ok()?;
    file.seek(SeekFrom::End(-(count as i64))).ok()?;
    let mut seen = vec![0; count];
    file.read_exact(&mut seen).ok()?;
    let times = table.as_chunks::<12>().0.iter().map(|t| i64::from_le_bytes(*t.first_chunk().expect("12 bytes")));
    Some(times.zip(seen).map(|(t, s)| (t, Seen::of(s))).collect())
}

/// Where following a clip's object needs a look, on the timeline, in what is made of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// From and to where the model is not sure of the outline.
    pub unsure: Vec<(i64, i64)>,
    /// From and to where it does not see the object though no mark says it is gone.
    pub gone: Vec<(i64, i64)>,
}

/// Parts shorter than this are not worth a look, and those closer together are one.
const WORTH_US: i64 = 150_000;
const APART_US: i64 = 400_000;

/// What was read of chunks made before, by path: they never change.
static SEEN: Mutex<Option<HashMap<PathBuf, SeenFrames>>> = Mutex::new(None);

type SeenFrames = Arc<Vec<(i64, Seen)>>;

fn seen_of(path: PathBuf) -> Option<SeenFrames> {
    let mut kept = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let kept = kept.get_or_insert_default();
    if let Some(seen) = kept.get(&path) {
        return Some(seen.clone());
    }
    let seen = Arc::new(seen_in(&path)?);
    if kept.len() > 2_000 {
        kept.clear();
    }
    kept.insert(path, seen.clone());
    Some(seen)
}

/// The report of a clip with an object; `None` without one.
pub fn report(cache_dir: &Path, project: &Project, clip: &Clip) -> Option<Report> {
    let marks = marks_of(clip);
    let asset = project.clip_asset(clip).filter(|_| !marks.is_empty())?;
    let key = file_key(&asset.path);
    let step = (project.frame_duration_us().round() as i64).max(1);
    let mut report = Report::default();
    let frames = if asset.kind == AssetKind::Image { 1 } else { (clip.duration_us / step).max(1) };
    let add = |parts: &mut Vec<(i64, i64)>, t: i64| match parts.last_mut() {
        Some(part) if t <= part.1 + APART_US => part.1 = t + step,
        _ => parts.push((t, t + step)),
    };
    for t in (0..frames).map(|i| clip.start_us + (i as f64 * project.frame_duration_us()).round() as i64) {
        let at = shown_at(clip, asset, t);
        let Some((mark, backward)) = followed(marks, at) else { continue };
        let name = track_name(asset, &marks[mark], backward);
        let Some(seen) = seen_of(chunk_path(cache_dir, &key, &name, chunk_of(at))) else { continue };
        let i = seen.partition_point(|(t, _)| *t <= at).saturating_sub(1);
        match seen.get(i).map(|(_, seen)| *seen) {
            Some(Seen::Unsure) => add(&mut report.unsure, t),
            Some(Seen::Gone) => add(&mut report.gone, t),
            Some(Seen::Sure) | None => {}
        }
    }
    for parts in [&mut report.unsure, &mut report.gone] {
        parts.retain(|(from, to)| to - from >= WORTH_US.min(clip.duration_us));
    }
    Some(report)
}

/// The luminance of a picture smoothed over a square of side `2 * r + 1`, by running sums.
fn box_mean(v: &[f32], (w, h): (usize, usize), r: usize) -> Vec<f32> {
    let mut across = vec![0.0; w * h];
    for (row, out) in v.chunks_exact(w).zip(across.chunks_exact_mut(w)) {
        let mut sum: f32 = row[..(r + 1).min(w)].iter().sum();
        let mut count = (r + 1).min(w);
        for x in 0..w {
            out[x] = sum / count as f32;
            if x + r + 1 < w {
                sum += row[x + r + 1];
                count += 1;
            }
            if x >= r {
                sum -= row[x - r];
                count -= 1;
            }
        }
    }
    let mut out = vec![0.0; w * h];
    let mut sums = vec![0.0f32; w];
    let mut count = (r + 1).min(h);
    for row in across.chunks_exact(w).take(count) {
        sums.iter_mut().zip(row).for_each(|(s, v)| *s += v);
    }
    for y in 0..h {
        out[y * w..][..w].iter_mut().zip(&sums).for_each(|(o, s)| *o = s / count as f32);
        if y + r + 1 < h {
            sums.iter_mut().zip(&across[(y + r + 1) * w..][..w]).for_each(|(s, v)| *s += v);
            count += 1;
        }
        if y >= r {
            sums.iter_mut().zip(&across[(y - r) * w..][..w]).for_each(|(s, v)| *s -= v);
            count -= 1;
        }
    }
    out
}

/// The outline of an object over a picture of `size` (upright RGBA) from the model's coarse `grid` of `side` × `side`
/// values over it, positive on the object. The grid tells which side of an edge a pixel is on; the edge itself is where
/// the picture has it (a guided filter), so fur and corners the grid cannot hold come out.
pub fn outline(grid: &[f32], side: usize, picture: &[u8], (width, height): (u32, u32)) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let grid = box_mean(grid, (side, side), 1);
    let place = |i: usize, n: usize| {
        let at = ((i as f32 + 0.5) * side as f32 / n as f32 - 0.5).clamp(0.0, side as f32 - 1.0);
        (at as usize, (at as usize + 1).min(side - 1), at.fract())
    };
    let columns: Vec<_> = (0..w).map(|x| place(x, w)).collect();
    let mut inside = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1, fy) = place(y, h);
        inside.extend(columns.iter().map(|&(x0, x1, fx)| {
            let top = grid[y0 * side + x0] * (1.0 - fx) + grid[y0 * side + x1] * fx;
            let bottom = grid[y1 * side + x0] * (1.0 - fx) + grid[y1 * side + x1] * fx;
            if top * (1.0 - fy) + bottom * fy > 0.0 { 1.0f32 } else { 0.0 }
        }));
    }
    if !inside.contains(&1.0) {
        return vec![0; w * h];
    }
    let reach = (width.max(height) as f32 / LONG_SIDE as f32 * REACH).round().max(1.0) as usize;
    let light: Vec<f32> = picture
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 255.0)
        .collect();
    let mean = |v: &[f32]| box_mean(v, (w, h), reach);
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<f32>>();
    let (of_light, of_inside) = (mean(&light), mean(&inside));
    let (squares, together) = (mean(&product(&light, &light)), mean(&product(&light, &inside)));
    let slope: Vec<f32> = (0..w * h)
        .map(|i| (together[i] - of_light[i] * of_inside[i]) / (squares[i] - of_light[i] * of_light[i] + EVEN))
        .collect();
    let base: Vec<f32> = (0..w * h).map(|i| of_inside[i] - slope[i] * of_light[i]).collect();
    let (slope, base) = (mean(&slope), mean(&base));
    (0..w * h)
        .map(|i| (((slope[i] * light[i] + base[i] - 0.5) * CRISP + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// How far from the grid's edge the picture's is looked for, in pixels of a picture `LONG_SIDE` long.
const REACH: f32 = 6.0;
/// How much the light must vary for an edge to count as one.
const EVEN: f32 = 1e-3;
/// How much steeper than the filter leaves it the edge gets.
const CRISP: f32 = 1.8;

/// The frames of a file in the order a track goes through them, squeezed into upright squares as the model looks at
/// them.
pub struct Frames {
    decoder: VideoDecoder,
    /// For each pixel of an upright square the pixel of the frame as stored.
    square: Vec<usize>,
    /// The same for the outlines, and their upright size.
    outline: Vec<usize>,
    upright: (u32, u32),
    size: (u32, u32),
    side: u32,
    image: bool,
    /// Backwards the frames come in blocks, each decoded forwards: those before `end` are still to come.
    block: Vec<(i64, Vec<u8>)>,
    block_us: i64,
    end: i64,
    /// Forwards, the frames decoded and not given yet.
    pending: [Option<DecodedFrame>; 2],
    last: i64,
    backward: bool,
}

/// Frames decoded and kept at once on the way back.
const BLOCK: f64 = 32.0;

/// Where a track starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// At the frame that shows at this time, which comes first.
    Mark(i64),
    /// Past the frame at this time.
    After(i64),
}

impl Frames {
    /// To look at single frames.
    pub fn open(asset: &Asset, side: u32) -> Result<Self> {
        Ok(Self::of(VideoDecoder::open(Path::new(&asset.path))?, asset, side))
    }

    /// To read many frames in a row, with the hardware's decoder where there is one.
    pub fn open_to_follow(asset: &Asset, side: u32) -> Result<Self> {
        Ok(Self::of(VideoDecoder::open_to_read(Path::new(&asset.path))?, asset, side))
    }

    fn of(decoder: VideoDecoder, asset: &Asset, side: u32) -> Self {
        let size = matte_size(decoder.source_size());
        let (upright, outline) = upright_pixels(size, asset);
        let fps = if asset.fps > 0.0 { asset.fps.min(240.0) } else { 30.0 };
        Self {
            image: decoder.is_image(),
            decoder,
            square: upright_pixels((side, side), asset).1,
            outline,
            upright,
            size,
            side,
            block: Vec::new(),
            block_us: (BLOCK / fps * 1e6) as i64,
            end: 0,
            pending: [None, None],
            last: i64::MIN,
            backward: false,
        }
    }

    /// The size of the outlines as stored, and upright.
    pub fn sizes(&self) -> [(u32, u32); 2] {
        [self.size, self.upright]
    }

    /// For each pixel of an upright outline the pixel of the frame as stored.
    pub fn places(&self) -> &[usize] {
        &self.outline
    }

    /// An upright outline as the file stores its frames.
    pub fn stored(&self, alpha: &[u8]) -> Vec<u8> {
        let mut stored = vec![0; alpha.len()];
        self.outline.iter().zip(alpha).for_each(|(&i, &a)| stored[i] = a);
        stored
    }

    /// A stored outline, white with it in alpha, turned upright.
    pub fn upright(&self, stored: &Image) -> Option<Vec<u8>> {
        ((stored.width, stored.height) == self.size)
            .then(|| self.outline.iter().map(|&i| stored.data[i * 4 + 3]).collect())
    }

    pub fn start(&mut self, from: From, backward: bool) -> Result<()> {
        self.backward = backward;
        self.block.clear();
        self.pending = [None, None];
        self.last = i64::MIN;
        if self.image {
            self.decoder.seek(0)?;
            return Ok(());
        }
        match from {
            From::Mark(at) => {
                self.decoder.seek(at)?;
                let [marked, next] = self.decoder.frame_covering(at, [None, None])?;
                // A file may start after the time that shows its first frame.
                let (marked, next) = if marked.is_none() { (next, None) } else { (marked, next) };
                if !backward {
                    self.pending = [marked, next];
                } else if let Some((t, frame)) = marked {
                    let square = self.squeezed(&frame, t)?;
                    self.block.push((t, square));
                    self.end = t;
                } else {
                    self.end = 0;
                }
            }
            From::After(at) => {
                self.end = at;
                self.last = at;
                if !backward {
                    self.decoder.seek(at)?;
                }
            }
        }
        Ok(())
    }

    fn squeezed(&mut self, frame: &ffmpeg_next::frame::Video, t: i64) -> Result<Vec<u8>> {
        let small = self.decoder.convert(frame, t, self.side, self.side)?;
        Ok(crate::matte::turned(&small.data, &self.square))
    }

    /// The next frame's time and its upright square of RGBA; `None` past the last one of the file.
    pub fn next_frame(&mut self) -> Result<Option<(i64, Vec<u8>)>> {
        if self.backward && !self.image {
            return self.previous();
        }
        loop {
            let next = self.pending[0].take().or_else(|| self.pending[1].take());
            let Some((t, frame)) = (match next {
                Some(frame) => Some(frame),
                None if self.image && self.last != i64::MIN => None,
                None => self.decoder.next_frame()?,
            }) else {
                return Ok(None);
            };
            if t <= self.last {
                continue;
            }
            self.last = t;
            return Ok(Some((t, self.squeezed(&frame, t)?)));
        }
    }

    fn previous(&mut self) -> Result<Option<(i64, Vec<u8>)>> {
        while self.block.is_empty() && self.end > 0 {
            let start = (self.end - self.block_us).max(0);
            // Frames stamped before the file's start show at it.
            let from = if start == 0 { i64::MIN } else { start };
            self.decoder.seek(start)?;
            let mut last = i64::MIN;
            while let Some((t, frame)) = self.decoder.next_frame()? {
                if t >= self.end {
                    break;
                }
                if t >= from && t > last {
                    last = t;
                    let square = self.squeezed(&frame, t)?;
                    self.block.push((t, square));
                }
            }
            self.end = start;
        }
        Ok(self.block.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at_us: i64, there: bool) -> CutoutMark {
        let point = vec![[0.5, 0.5]];
        let (add, remove) = if there { (point, Vec::new()) } else { (Vec::new(), point) };
        CutoutMark { at_us, add, remove }
    }

    #[test]
    fn a_frame_follows_the_nearest_mark_and_none_where_the_object_is_gone() {
        let marks = [mark(1_000, true), mark(5_000, true), mark(7_000, false), mark(9_000, true)];
        let at = |t| followed(&marks, t);
        assert_eq!([at(0), at(1_000), at(2_999)], [Some((0, true)), Some((0, false)), Some((0, false))]);
        assert_eq!([at(3_000), at(5_000), at(6_999)], [Some((1, true)), Some((1, false)), Some((1, false))]);
        assert_eq!([at(7_000), at(7_001), at(9_000)], [None, Some((3, true)), Some((3, false))]);
        assert_eq!(followed(&marks[2..3], 8_000), None);
    }

    /// Correcting a frame must not make the ones nearer to another mark again.
    #[test]
    fn another_mark_leaves_the_tracks_of_the_others_as_they_were() {
        let chunks: BTreeSet<i64> = (0..=9).collect();
        let one = tracks(&[mark(0, true)], &chunks);
        assert_eq!(one, [Track { mark: mark(0, true), backward: false, to: 9 }]);
        let two = tracks(&[mark(0, true), mark(12_000_000, true)], &chunks);
        let reach: Vec<_> = two.iter().map(|t| (t.mark.at_us, t.backward, t.to)).collect();
        assert_eq!(reach, [(0, false, 2), (12_000_000, true, 3), (12_000_000, false, 9)]);
    }
}
