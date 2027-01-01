//! Person mattes: the outline of the person in every frame of a file as 8-bit alpha, made once in the
//! background and kept per file like preview proxies, so every clip of the file, its splits and other projects
//! share it. A clip with a background (`model::Background`) draws the person over its fill with it, in the
//! preview and in export alike.
//!
//! A matte covers the whole frame in the file's stored orientation, at the frame's own size up to `LONG_SIDE`, so
//! the GPU samples it with the frame's texture coordinates. Files are cut into chunks of 2 s of source time and only
//! the chunks clips show are made: a long take cut down to a minute costs a minute. Each chunk also keeps the frame
//! shown at its start, so the matte of whatever frame shows at a source time is in that time's chunk, the one file
//! the preview and export both read. Its frame is found by the time the decoder gave it, so a preview proxy, which
//! keeps the original's frame times, finds the same matte. Making them needs a person model, which this crate does
//! not run: the caller passes one in (`nuzky_vision::matte`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{Context as _, Result, bail};

use crate::audio::lock_cache;
use crate::effects::{source_time, transition_window};
use crate::gpu::{Image, texture_uv};
use crate::key::Key;
use crate::media::{VideoDecoder, file_key};
use crate::model::{Asset, AssetKind, Clip, ClipContent, Cutout, Project, TrackKind};
use crate::proxy::PHONE;
use crate::render::{settled, visible_clips};
use crate::retime::NEAR_US;
use ffmpeg_next as ff;

/// Raised whenever mattes are made differently, so ones made before are made again.
pub const MATTE_VERSION: &str = "m3";
/// How what a person holds is told from them; another version makes it again, as another one of the mattes must.
const HELD_VERSION: &str = "h3";
/// The longer side of a matte at most: about the size the preview shows a clip at, and half of a 1080p export's,
/// which the GPU's filtering fills in smoothly.
pub const LONG_SIDE: u32 = 960;
pub(crate) const CHUNK_US: i64 = 2_000_000;
/// Decoded before a run of chunks, so the model has seen the person before the first frame it keeps.
const CONTEXT_US: i64 = 300_000;
/// How much of the file goes to the person model at once at least: two frames of a 30 fps video, four on a phone, which
/// then takes half as long and draws outlines 0.2 of 255 levels off (10 s of a speaker on a chair, at most 0.5 % of a
/// frame's pixels far off). A model that looks closely at the last of them only stays fast, and a hand does not get far
/// meanwhile.
const TOGETHER_US: i64 = if PHONE { 125_000 } else { 60_000 };
/// Most frames a chunk can hold: 2 s at 240 fps, with room for odd timestamps.
pub(crate) const MAX_FRAMES: usize = 1024;
/// The share of a frame a person covers at least: one an eighth as tall as the frame covers 1.3 %, and the specks the
/// model sees in pictures without people came to 0.2 % at most.
const PERSON_SHARE: f32 = 0.005;
const MAGIC: &[u8; 4] = b"NZM1";
/// Chunks a renderer keeps read, each a second or two of mattes.
const KEPT_CHUNKS: usize = 8;

pub(crate) fn chunk_of(t_us: i64) -> i64 {
    t_us.max(0) / CHUNK_US
}

/// Names are `<size>-<time>-<path hash>.<chunk>.<version>.bin`, after the file as it is now.
fn chunk_path(dir: &Path, key: &str, chunk: i64) -> PathBuf {
    dir.join("matte").join(format!("{key}.{chunk}.{MATTE_VERSION}.bin"))
}

/// The matte of the one frame a file shows at `at_us`, made ahead of its chunk (`glance`). Its name starts as a chunk's.
fn glance_path(dir: &Path, key: &str, at_us: i64) -> PathBuf {
    dir.join("matte").join(format!("{key}.at{at_us}.{MATTE_VERSION}.bin"))
}

/// Stands beside the chunks of a file until a person is seen in one of them; its clips show as recorded meanwhile.
fn nobody_path(dir: &Path, key: &str) -> PathBuf {
    dir.join("matte").join(format!("{key}.nobody.{MATTE_VERSION}.bin"))
}

/// Whether no person was seen in the frames of the file at `source` looked at so far, so a background would leave
/// nothing of it.
pub fn nobody(cache_dir: &Path, source: &str) -> bool {
    nobody_path(cache_dir, &file_key(source)).exists()
}

/// Whether a chunk of the file, or the mark that nobody is in them, was made before.
fn looked_at(cache_dir: &Path, key: &str) -> bool {
    let (start, end) = (format!("{key}."), format!(".{MATTE_VERSION}.bin"));
    let names = std::fs::read_dir(cache_dir.join("matte")).into_iter().flatten().flatten().map(|e| e.file_name());
    names.map(|n| n.to_string_lossy().into_owned()).any(|n| n.starts_with(&start) && n.ends_with(&end))
}

/// Each file a drawn clip with a background shows, with the chunks of it that clips show. Hidden tracks
/// are left out, as the preview and export leave them out.
pub fn needed(project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    let cut_out = cut_out(project);
    shown_chunks(project, |clip, _| cut_out(clip))
}

/// The parts of the timeline in which a clip's person is cut out.
fn cut_out(project: &Project) -> impl Fn(&Clip) -> Vec<(i64, i64)> + '_ {
    let fronts = scenes_of(project, |c| crate::graphics::behind_person(c) || crate::graphics::holds_person(c));
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    move |clip| {
        let ClipContent::Media { background, chroma_key, cutout, .. } = &clip.content else { return Vec::new() };
        // A chroma key or a marked object is what the background goes behind; only a graphic behind the person still
        // needs them, unless the clip shows nothing but its object.
        let object = matches!(cutout, Cutout::Object { remove: false, .. });
        if Key::of(chroma_key).is_some() || object {
            Vec::new()
        } else if cutout.is_none() && !background.is_none() {
            WHOLE_CLIP.to_vec()
        } else if main.is_some_and(|t| t.clips.iter().any(|c| c.id == clip.id)) {
            fronts.clone()
        } else {
            Vec::new()
        }
    }
}

/// The chunks of the main track's files that show in the parts of the timeline `ranges` and are not made yet.
pub fn missing_in(cache_dir: &Path, project: &Project, ranges: &[(i64, i64)]) -> Vec<(Asset, BTreeSet<i64>)> {
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    let files = shown_chunks(project, |clip, _| {
        if main.is_some_and(|t| t.clips.iter().any(|c| c.id == clip.id)) { ranges.to_vec() } else { Vec::new() }
    });
    unmade(files, |_, key, c| chunk_path(cache_dir, key, c))
}

/// `files` with only the chunks that are not at their `path` yet, without the files that have them all.
pub(crate) fn unmade(
    files: Vec<(Asset, BTreeSet<i64>)>,
    path: impl Fn(&Asset, &str, i64) -> PathBuf,
) -> Vec<(Asset, BTreeSet<i64>)> {
    let left = files.into_iter().map(|(asset, mut chunks)| {
        let key = file_key(&asset.path);
        chunks.retain(|&c| !path(&asset, &key, c).exists());
        (asset, chunks)
    });
    left.filter(|(_, chunks)| !chunks.is_empty()).collect()
}

/// The first and last of each run of consecutive `chunks`, which decodes in one pass.
pub(crate) fn runs_of(chunks: Vec<i64>) -> Vec<(i64, i64)> {
    chunks.chunk_by(|a, b| a + 1 == *b).map(|run| (run[0], run[run.len() - 1])).collect()
}

/// When clip `i` of a track is last shown: the outgoing clip of a transition plays on past its end, the incoming one
/// holds its first frame. Only the `main` track has transitions.
pub(crate) fn shown_until(clips: &[Clip], i: usize, main: bool) -> i64 {
    let end = clips[i].end_us();
    clips.get(i + 1).filter(|_| main).and_then(transition_window).map_or(end, |w| w.1.max(end))
}

/// The first and last source time of `asset` that clip `i` of a track shows.
pub(crate) fn shown_span(clips: &[Clip], i: usize, asset: &Asset, main: bool) -> (i64, i64) {
    let last = (asset.duration_us - 1).max(0);
    let at = |t: i64| source_time(&clips[i], t).clamp(0, last);
    let (a, b) = (at(clips[i].start_us), at(shown_until(clips, i, main)));
    (a.min(b), a.max(b))
}

/// The part of the timeline `shown_chunks` takes for all a clip shows.
pub(crate) const WHOLE_CLIP: [(i64, i64); 1] = [(i64::MIN, i64::MAX)];

/// Each file the drawn clips show, with the chunks of it that they show in the parts of the timeline `wants` gives.
pub(crate) fn shown_chunks(
    project: &Project,
    wants: impl Fn(&Clip, &Asset) -> Vec<(i64, i64)>,
) -> Vec<(Asset, BTreeSet<i64>)> {
    let mut files: Vec<(Asset, BTreeSet<i64>)> = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden) {
        for (i, clip) in track.clips.iter().enumerate() {
            let Some(asset) = project.clip_asset(clip).filter(|a| a.kind != AssetKind::Audio) else { continue };
            let parts = wants(clip, asset);
            if parts.is_empty() {
                continue;
            }
            let mut chunks = BTreeSet::new();
            if asset.kind == AssetKind::Image {
                chunks.insert(0);
            } else {
                let end = shown_until(&track.clips, i, track.id == crate::edit::MAIN_TRACK);
                let last = (asset.duration_us - 1).max(0);
                for (from, to) in parts.into_iter().map(|(a, b)| (a.max(clip.start_us), b.min(end))) {
                    if from >= to {
                        continue;
                    }
                    // Played backwards, the clip starts at the end of its part of the file.
                    let (a, b) = (source_time(clip, from).clamp(0, last), source_time(clip, to).clamp(0, last));
                    chunks.extend(chunk_of(a.min(b))..=chunk_of(a.max(b)));
                }
            }
            if chunks.is_empty() {
                continue;
            }
            match files.iter_mut().find(|(a, _)| a.path == asset.path) {
                Some((_, set)) => set.extend(chunks),
                None => files.push((asset.clone(), chunks)),
            }
        }
    }
    files
}

/// How often what a person holds is looked for: the subject model takes seconds a frame, and a chair or a dog on a lap
/// moves little.
const HELD_US: i64 = 3 * CHUNK_US;

/// The part of a file's work that finds what its person holds or sits on during look number `look`: beside the chunks,
/// which count from 0, these count down from -1.
fn held_part(look: i64) -> i64 {
    -1 - look
}

/// The look of a part `held_part` gave, or `None` for a chunk of the person's outline.
pub fn held_look(part: i64) -> Option<i64> {
    (part < 0).then_some(-1 - part)
}

/// The source time of a look, whose frame's matte it needs.
pub fn held_at_us(asset: &Asset, look: i64) -> i64 {
    if asset.kind == AssetKind::Image {
        return 0;
    }
    (look * HELD_US + HELD_US / 2).min((asset.duration_us - 1).max(0))
}

/// The chunk of the person's outline that look needs.
pub fn held_outline(asset: &Asset, look: i64) -> i64 {
    chunk_of(held_at_us(asset, look))
}

/// What the person of a file holds in the middle of a look; empty when nothing was looked for or found.
fn held_path(dir: &Path, key: &str, look: i64) -> PathBuf {
    dir.join("held").join(format!("{key}.{look}.{HELD_VERSION}.bin"))
}

/// Looks this process could not take for want of the subject model or of memory for it: nothing waits for them, and they
/// are taken again once it is there and before an export (`look_again`).
static UNSEEN: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

fn unseen() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    UNSEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes the looks that failed again; for when models were installed, and before an export.
pub fn look_again() {
    unseen().clear();
}

/// Whether a person of `project` stands in a 3D scene without what they hold, looked for or not.
pub fn held_unseen(cache_dir: &Path, project: &Project) -> bool {
    held(project).into_iter().any(|(asset, chunks)| {
        let key = file_key(&asset.path);
        looks(chunks).into_iter().any(|look| !held_path(cache_dir, &key, look).exists())
    })
}

fn looks(chunks: BTreeSet<i64>) -> BTreeSet<i64> {
    chunks.into_iter().map(|c| c * CHUNK_US / HELD_US).collect()
}

/// The chunks of each file in which the person stands in a 3D scene, which shows what they hold with them.
fn held(project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    let stands = stands(project);
    shown_chunks(project, |clip, _| stands(clip))
}

/// The parts of the timeline in which a clip's person stands in a 3D scene.
fn stands(project: &Project) -> impl Fn(&Clip) -> Vec<(i64, i64)> + '_ {
    let scenes = scenes_of(project, crate::graphics::holds_person);
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    move |clip| {
        let own = main.is_some_and(|t| t.clips.iter().any(|c| c.id == clip.id));
        let cut = matches!(&clip.content, ClipContent::Media { chroma_key, cutout, .. }
            if Key::of(chroma_key).is_some() || matches!(cutout, Cutout::Object { remove: false, .. }));
        if own && !cut { scenes.clone() } else { Vec::new() }
    }
}

/// When the graphics `which` picks show.
fn scenes_of(project: &Project, which: impl Fn(&Clip) -> bool) -> Vec<(i64, i64)> {
    let clips = project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips);
    clips.filter(|c| which(c)).map(|c| (c.start_us, c.end_us())).collect()
}

/// What `needed` asks for that is not made yet, and for a person in a 3D scene the parts that find what they hold.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    let mut files = needed(project);
    for (asset, chunks) in &mut files {
        let key = file_key(&asset.path);
        chunks.retain(|&c| !chunk_path(cache_dir, &key, c).exists());
    }
    for (asset, chunks) in held(project) {
        let key = file_key(&asset.path);
        let left = looks(chunks).into_iter().filter(|&look| {
            let path = held_path(cache_dir, &key, look);
            !path.exists() && !unseen().contains(&path)
        });
        let left = left.map(held_part);
        if let Some((_, parts)) = files.iter_mut().find(|(a, _)| a.path == asset.path) {
            parts.extend(left);
        }
    }
    files.retain(|(_, parts)| !parts.is_empty());
    files
}

/// What some frames of the timeline show of a file: the source times whose mattes are not made yet and the looks at what
/// the person holds there not taken yet.
pub struct Glance {
    pub asset: Asset,
    pub at_us: BTreeSet<i64>,
    pub looks: BTreeSet<i64>,
}

/// What the timeline's frames at `times` need that is not made yet.
pub fn missing_at(cache_dir: &Path, project: &Project, times: &[i64]) -> Vec<Glance> {
    let (cut_out, stands) = (cut_out(project), stands(project));
    let times: Vec<i64> = times.iter().map(|&t| settled(project, t)).collect();
    let mut files: Vec<Glance> = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
        for (t, clip) in times.iter().flat_map(|&t| visible_clips(track, t).map(move |v| (t, v.clip))) {
            let Some(asset) = project.clip_asset(clip).filter(|a| a.kind != AssetKind::Audio) else { continue };
            let within = |parts: Vec<(i64, i64)>| parts.iter().any(|&(from, to)| (from..to).contains(&t));
            if !within(cut_out(clip)) {
                continue;
            }
            let last = (asset.duration_us - 1).max(0);
            let at = if asset.kind == AssetKind::Image { 0 } else { source_time(clip, t).clamp(0, last) };
            let key = file_key(&asset.path);
            let look = Some(at / HELD_US).filter(|&look| {
                let path = held_path(cache_dir, &key, look);
                within(stands(clip)) && !path.exists() && !unseen().contains(&path)
            });
            let made = chunk_path(cache_dir, &key, chunk_of(at)).exists() || glance_path(cache_dir, &key, at).exists();
            if made && look.is_none() {
                continue;
            }
            let at = (!made).then_some(at);
            match files.iter_mut().find(|file| file.asset.path == asset.path) {
                Some(file) => {
                    file.at_us.extend(at);
                    file.looks.extend(look);
                }
                None => files.push(Glance {
                    asset: asset.clone(),
                    at_us: at.into_iter().collect(),
                    looks: look.into_iter().collect(),
                }),
            }
        }
    }
    files
}

/// Finds everything that stands out in a picture: its upright RGBA and size in, the alpha of each pixel out; `None` when
/// this computer cannot.
pub type Subject<'a> = dyn FnMut(&[u8], (u32, u32)) -> Result<Option<Vec<u8>>> + 'a;

/// Finds what the person of `asset` holds, wears or sits on in the middle of look `look`, whose matte is made: what
/// stands out in the frame and is not them. A little of their edge counts too, so no gap opens as they move.
pub fn prepare_held(cache_dir: &Path, asset: &Asset, look: i64, subject: &mut Subject) -> Result<()> {
    let key = file_key(&asset.path);
    let path = held_path(cache_dir, &key, look);
    if path.exists() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    let size = matte_size(decoder.source_size());
    let (upright, shown) = upright_pixels(size, asset);
    let middle = held_at_us(asset, look);
    let mut found = Vec::new();
    if !decoder.is_image() {
        decoder.seek(middle)?;
    }
    let [covering, next] = decoder.frame_covering(middle, [None, None])?;
    let frame = covering.or(next);
    let mut mattes = Mattes::new(cache_dir.to_path_buf());
    let person = frame.as_ref().and_then(|(t, _)| mattes.alpha(&asset.path, middle, *t));
    if let (Some((t, frame)), Some(person)) = (frame, person) {
        let small = decoder.convert(&frame, t, size.0, size.1)?;
        let picture = turned(&small.data, &shown);
        let Some(all) = subject(&picture, upright)? else {
            unseen().insert(path);
            return Ok(());
        };
        let own: Vec<u8> = shown.iter().map(|&i| person.data[i * 4 + 3]).collect();
        let kept = solid_beside(&all, &own, upright);
        let mut alpha = vec![0; shown.len()];
        for (&i, &a) in shown.iter().zip(&kept) {
            alpha[i] = a;
        }
        found = encoded(&alpha, size)?;
    }
    let dir = path.parent().unwrap_or(cache_dir);
    std::fs::create_dir_all(dir).context("CACHE_UNAVAILABLE: writing what a person holds")?;
    crate::replace::write_whole(&path, &found).context("CACHE_UNAVAILABLE: writing what a person holds")?;
    remove_others(&path);
    Ok(())
}

/// What of `all` that stands out lies beside the `person` and is more than a rim of them: a dog or a chair, not the
/// strands of hair a second model sees a little wider, which would stay behind as a ghost when the head turns.
fn solid_beside(all: &[u8], person: &[u8], size: (u32, u32)) -> Vec<u8> {
    let part = |share: u32| (size.0.max(size.1) / share).max(1) as usize;
    let inverse = |v: &[u8]| v.iter().map(|a| 255 - a).collect::<Vec<u8>>();
    let inner = eroded(person, size, part(110));
    let beside: Vec<u8> = all.iter().zip(&inner).map(|(&a, &p)| (a as u16 * (255 - p) as u16 / 255) as u8).collect();
    let cores = eroded(&beside, size, part(60));
    let grown = inverse(&eroded(&inverse(&cores), size, part(48)));
    let mut kept: Vec<u8> = beside.iter().zip(grown).map(|(&a, g)| a.min(g)).collect();
    // The outline of a hand in the dog's fur comes and goes: what the person and the dog enclose is theirs.
    let both: Vec<u8> = kept.iter().zip(person).map(|(&a, &p)| a.max(p)).collect();
    for k in small_holes(&kept, size).into_iter().chain(small_holes(&both, size)) {
        kept[k] = kept[k].max(all[k]);
    }
    kept
}

/// The pixels of gaps in `shape` that it closes all round and that take up to a fiftieth of the picture each.
fn small_holes(shape: &[u8], (w, h): (u32, u32)) -> Vec<usize> {
    const SOLID: u8 = 230;
    let (w, h) = (w as usize, h as usize);
    let mut seen: Vec<bool> = shape.iter().map(|&a| a >= SOLID).collect();
    let mut holes = Vec::new();
    for start in 0..w * h {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let (mut gap, mut next, mut open) = (vec![start], 0, false);
        while let Some(&k) = gap.get(next) {
            next += 1;
            let (x, y) = (k % w, k / w);
            open |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            let around =
                [(x > 0, k.wrapping_sub(1)), (x + 1 < w, k + 1), (y > 0, k.wrapping_sub(w)), (y + 1 < h, k + w)];
            for (_, to) in around.into_iter().filter(|(inside, _)| *inside) {
                if !std::mem::replace(&mut seen[to], true) {
                    gap.push(to);
                }
            }
        }
        if !open && gap.len() <= w * h / 50 {
            holes.append(&mut gap);
        }
    }
    holes
}

/// `alpha` with its edge moved in by `by` pixels.
fn eroded(alpha: &[u8], (w, h): (u32, u32), by: usize) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = alpha.to_vec();
    for (len, lines, step, next) in [(w, h, 1, w), (h, w, w, 1)] {
        let from = out.clone();
        for line in 0..lines {
            for k in 0..len {
                let (a, b) = (k.saturating_sub(by), (k + by).min(len - 1));
                out[line * next + k * step] = (a..=b).map(|x| from[line * next + x * step]).min().unwrap_or(0);
            }
        }
    }
    out
}

/// The person model: the upright RGBA frames of a stretch of the file in order, a few at once, with their width and
/// height and whether the first of them starts the stretch; the person's alpha, 0..1, in each pixel of each out.
pub type Segment<'a> = dyn FnMut(&[Vec<u8>], (u32, u32), bool) -> Result<Vec<Vec<f32>>> + 'a;

/// The size of the mattes of a frame stored at `width` × `height`.
pub(crate) fn matte_size((width, height): (u32, u32)) -> (u32, u32) {
    let scale = (LONG_SIDE as f32 / width.max(height).max(1) as f32).min(1.0);
    ((width as f32 * scale).round().max(2.0) as u32, (height as f32 * scale).round().max(2.0) as u32)
}

/// Makes the `chunks` of `asset`'s matte that are not made yet, from the file itself, whose frames export shows.
/// Other callers for the same file wait for this one. An error from `progress` stops it and leaves no unfinished
/// chunk.
pub fn prepare(
    cache_dir: &Path,
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    segment: &mut Segment,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let _lock = lock_cache(&cache_dir.join("matte").join(&key), &mut |p| progress(p))?;
    let todo: Vec<i64> =
        chunks.iter().copied().filter(|&c| c >= 0 && !chunk_path(cache_dir, &key, c).exists()).collect();
    if todo.is_empty() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open_to_read(Path::new(&asset.path))?;
    let mut nobody = Nobody::until_seen(cache_dir, &key)?;
    let runs = runs_of(todo);
    let fps = if asset.fps > 0.0 { asset.fps.min(240.0) } else { 30.0 };
    let total = if decoder.is_image() {
        1.0
    } else {
        runs.iter().map(|(a, b)| (b - a + 1) as f64 * CHUNK_US as f64 / 1e6 * fps).sum::<f64>().max(1.0)
    };
    let size = matte_size(decoder.source_size());
    let mut done = 0.0;
    for (first, last) in runs {
        let (start, end) = (first * CHUNK_US, (last + 1) * CHUNK_US);
        let mut writer = ChunkWriter { dir: cache_dir, key: &key, size, current: first, frames: Vec::new() };
        outline(&mut decoder, asset, (start, end), &mut nobody, segment, &mut |t, alpha| {
            writer.add(t, &alpha, last)?;
            done += 1.0;
            progress((done / total).min(1.0) as f32)
        })?;
        // Chunks past the last frame are written empty, so nothing waits for them again.
        while writer.current <= last {
            writer.flush()?;
        }
        nobody.unmark();
    }
    Ok(())
}

/// Makes the matte of the one frame `asset` shows at `at_us`, as the start of a run of chunks would, for a picture that
/// cannot wait for them. An error from `check`, asked at every frame, stops it.
pub fn glance(
    cache_dir: &Path,
    asset: &Asset,
    at_us: i64,
    segment: &mut Segment,
    check: &mut dyn FnMut() -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let path = glance_path(cache_dir, &key, at_us);
    std::fs::create_dir_all(cache_dir.join("matte")).context("CACHE_UNAVAILABLE: writing the person's outline")?;
    if path.exists() || chunk_path(cache_dir, &key, chunk_of(at_us)).exists() {
        return Ok(());
    }
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    let mut nobody = Nobody::until_seen(cache_dir, &key)?;
    let mut shown = None;
    outline(&mut decoder, asset, (at_us, at_us + 1), &mut nobody, segment, &mut |t, alpha| {
        shown = Some((t, alpha));
        check()
    })?;
    let size = matte_size(decoder.source_size());
    let frames = shown.map(|(t, alpha)| anyhow::Ok((t, encoded(&alpha, size)?))).transpose()?;
    let frames: Vec<(i64, &[u8])> = frames.iter().map(|(t, png)| (*t, &png[..])).collect();
    write_chunk(&path, MAGIC, size, &frames, &[]).context("Writing the person's outline")?;
    nobody.unmark();
    Ok(())
}

/// Held while the mark that nobody is in a file is written or taken away, by a glance and the work on its chunks at once.
static MARKING: Mutex<()> = Mutex::new(());

/// The mark that nobody is in a file, which stands until a person is seen.
struct Nobody {
    path: PathBuf,
    seen: bool,
}

impl Nobody {
    fn until_seen(cache_dir: &Path, key: &str) -> Result<Self> {
        let path = nobody_path(cache_dir, key);
        let _marking = MARKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !looked_at(cache_dir, key) {
            std::fs::write(&path, []).context("CACHE_UNAVAILABLE: writing the person's outline")?;
            remove_others(&path);
        }
        Ok(Self { path, seen: false })
    }

    fn look(&mut self, person: &[f32]) {
        if !self.seen && person.iter().filter(|&&p| p > 0.5).count() as f32 >= PERSON_SHARE * person.len() as f32 {
            self.seen = true;
            self.unmark();
        }
    }

    /// Takes the mark away once a person was seen, also after a matte is written: until then other work on the file finds
    /// nothing made and marks it anew.
    fn unmark(&self) {
        if self.seen {
            let _marking = MARKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            std::fs::remove_file(&self.path).ok();
        }
    }
}

/// Gives the matte of each frame of `asset` shown from `start` to `end` in turn, after those of the frames just before,
/// which only show the model the person.
fn outline(
    decoder: &mut VideoDecoder,
    asset: &Asset,
    (start, end): (i64, i64),
    nobody: &mut Nobody,
    segment: &mut Segment,
    each: &mut dyn FnMut(i64, Vec<u8>) -> Result<()>,
) -> Result<()> {
    let size = matte_size(decoder.source_size());
    let (upright, shown) = upright_pixels(size, asset);
    if !decoder.is_image() {
        decoder.seek((start - CONTEXT_US).max(0))?;
    }
    // The frame waiting to be looked at. A decoder shows the last of frames at one time, and the last frame before
    // the start is the one shown at it, so a later frame at the same time, or before the context, takes its place.
    let mut pending: Option<(i64, ff::frame::Video)> = None;
    // The frames that go to the model together, and the time of the last one it was given.
    let mut together: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut given: Option<i64> = None;
    loop {
        let next = if decoder.is_image() && pending.is_some() { None } else { decoder.next_frame()? };
        if let (Some((t, _)), Some((waiting, _))) = (&next, &pending) {
            // A frame stamped before the one waiting is never shown.
            if *t < *waiting {
                continue;
            }
            if *t == *waiting || *t < start - CONTEXT_US {
                pending = next;
                continue;
            }
        }
        let Some((t, frame)) = std::mem::replace(&mut pending, next) else {
            if pending.is_none() {
                return Ok(());
            }
            continue;
        };
        let small = decoder.convert(&frame, t, size.0, size.1)?;
        together.push((t, turned(&small.data, &shown)));
        let last = pending.as_ref().is_none_or(|(t, _)| *t >= end);
        if !last && given.is_some_and(|given| t - given < TOGETHER_US) {
            continue;
        }
        let (times, pictures): (Vec<i64>, Vec<Vec<u8>>) = std::mem::take(&mut together).into_iter().unzip();
        let people = segment(&pictures, upright, given.is_none())?;
        given = Some(t);
        anyhow::ensure!(people.len() == times.len(), "The person model gave {} outlines", people.len());
        for (t, person) in times.into_iter().zip(people) {
            anyhow::ensure!(person.len() == shown.len(), "The person model gave {} pixels", person.len());
            nobody.look(&person);
            let mut alpha = vec![0; shown.len()];
            for (&i, &p) in shown.iter().zip(&person) {
                alpha[i] = (p * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            each(t, alpha)?;
            nobody.unmark();
        }
        if last {
            return Ok(());
        }
    }
}

/// The upright size of a frame stored at `size`, and for each of its pixels the stored pixel it shows: the way the
/// asset is shown, its rotation and then its mirroring, as `texture_uv` samples it.
pub(crate) fn upright_pixels((w, h): (u32, u32), asset: &Asset) -> ((u32, u32), Vec<usize>) {
    let (uw, uh) = if asset.rotation % 180 == 90 { (h, w) } else { (w, h) };
    let (w, h) = (w as usize, h as usize);
    let shown = (0..uw as usize * uh as usize)
        .map(|i| {
            let (x, y) = (i % uw as usize, i / uw as usize);
            let [u, v] =
                texture_uv((x as f32 + 0.5) / uw as f32, (y as f32 + 0.5) / uh as f32, asset.rotation, asset.mirror);
            ((v * h as f32) as usize).min(h - 1) * w + ((u * w as f32) as usize).min(w - 1)
        })
        .collect();
    ((uw, uh), shown)
}

/// The upright picture of the stored pixels `rgba`, as `upright_pixels` names them.
pub(crate) fn turned(rgba: &[u8], shown: &[usize]) -> Vec<u8> {
    let stored = rgba.as_chunks::<4>().0;
    let mut upright = vec![[0; 4]; shown.len()];
    for (to, &from) in upright.iter_mut().zip(shown) {
        *to = stored[from];
    }
    upright.into_flattened()
}

pub(crate) fn encoded(alpha: &[u8], (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(alpha).context("Encoding a matte")?;
    Ok(png)
}

/// Writes the mattes of `frames`, with a byte for each in `notes` or none, beside their final name and renames them into
/// place.
pub(crate) fn write_chunk(
    path: &Path,
    magic: &[u8; 4],
    size: (u32, u32),
    frames: &[(i64, &[u8])],
    notes: &[u8],
) -> Result<()> {
    let mut bytes = Vec::from(&magic[..]);
    for v in [size.0, size.1, frames.len() as u32] {
        bytes.extend(v.to_le_bytes());
    }
    for (t, png) in frames {
        bytes.extend(t.to_le_bytes());
        bytes.extend((png.len() as u32).to_le_bytes());
    }
    for (_, png) in frames {
        bytes.extend(*png);
    }
    bytes.extend(notes);
    crate::replace::write_whole(path, &bytes).context("CACHE_UNAVAILABLE: writing an outline")?;
    remove_others(path);
    Ok(())
}

struct ChunkWriter<'a> {
    dir: &'a Path,
    key: &'a str,
    /// Width and height of every matte, as stored.
    size: (u32, u32),
    /// The chunk the frames collected so far belong to.
    current: i64,
    /// The frames of the current chunk, after the one shown at its start when that one came before it.
    frames: Vec<(i64, Vec<u8>)>,
}

impl ChunkWriter<'_> {
    /// Keeps the matte of a frame of the run of chunks up to `last`; frames decoded before the run only showed the
    /// model the person.
    fn add(&mut self, t: i64, alpha: &[u8], last: i64) -> Result<()> {
        if chunk_of(t) > last {
            return Ok(());
        }
        let png = encoded(alpha, self.size)?;
        while chunk_of(t) > self.current {
            self.flush()?;
        }
        // Of the frames before the run, only the last shows at its start.
        if chunk_of(t) < self.current {
            self.frames.clear();
        }
        self.frames.push((t, png));
        Ok(())
    }

    /// Writes the current chunk, then moves on to the next, which starts with the last frame of this one, shown at its
    /// start until a frame of its own.
    fn flush(&mut self) -> Result<()> {
        let path = chunk_path(self.dir, self.key, self.current);
        let frames: Vec<(i64, &[u8])> = self.frames.iter().map(|(t, png)| (*t, &png[..])).collect();
        write_chunk(&path, MAGIC, self.size, &frames, &[])?;
        self.current += 1;
        let shown = self.frames.pop();
        self.frames = shown.into_iter().collect();
        Ok(())
    }
}

/// Removes this chunk as made for an earlier state of the file or by an earlier version: nothing reads it any more.
pub(crate) fn remove_others(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return;
    };
    // `<size>-<time>-<path hash>.<chunk>.<version>.bin`
    let parts = |name: &str| -> Option<(String, String)> {
        let mut pieces = name.split('.');
        let (key, chunk) = (pieces.next()?, pieces.next()?);
        Some((key.rsplit('-').next()?.to_owned(), chunk.to_owned()))
    };
    let Some(mine) = parts(&name) else { return };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let other = entry.file_name().to_string_lossy().into_owned();
        if other != name && other.ends_with(".bin") && parts(&other).as_ref() == Some(&mine) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// One chunk as read back: the size of its mattes, and each frame's time and where its PNG lies in `bytes`.
pub(crate) struct Chunk {
    bytes: Vec<u8>,
    size: (u32, u32),
    frames: Vec<(i64, std::ops::Range<usize>)>,
}

impl Chunk {
    /// Every count, size and offset is checked: a damaged file reads as missing.
    pub(crate) fn read(path: &Path, magic: &[u8; 4]) -> Option<Chunk> {
        Chunk::parsed(std::fs::read(path).ok()?, magic)
    }

    fn parsed(bytes: Vec<u8>, magic: &[u8; 4]) -> Option<Chunk> {
        let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let size = (u32_at(4)?, u32_at(8)?);
        if bytes.get(..4)? != magic || size.0.max(size.1) > LONG_SIDE || size.0.min(size.1) < 2 {
            return None;
        }
        let count = u32_at(12)? as usize;
        if count > MAX_FRAMES {
            return None;
        }
        let mut offset = 16 + count * 12;
        let mut frames = Vec::with_capacity(count);
        for i in 0..count {
            let at = 16 + i * 12;
            let t = i64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?);
            let len = u32_at(at + 8)? as usize;
            frames.push((t, offset..offset.checked_add(len)?));
            offset += len;
        }
        // A chunk of an object ends with a byte for each frame.
        (offset == bytes.len() || offset + count == bytes.len()).then_some(Chunk { bytes, size, frames })
    }

    /// The matte of the frame at `t_us`, or with `exact` false of the last one before it, as white RGBA with the
    /// person in alpha.
    pub(crate) fn alpha(&self, t_us: i64, exact: bool) -> Option<Image> {
        let i = self.frames.partition_point(|(t, _)| *t <= t_us + NEAR_US).checked_sub(1)?;
        if exact && self.frames[i].0 < t_us - NEAR_US {
            return None;
        }
        self.picture(i)
    }

    pub(crate) fn first(&self) -> Option<Image> {
        (!self.frames.is_empty()).then(|| self.picture(0))?
    }

    fn picture(&self, i: usize) -> Option<Image> {
        let mut reader =
            png::Decoder::new(std::io::Cursor::new(&self.bytes[self.frames[i].1.clone()])).read_info().ok()?;
        let mut alpha = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut alpha).ok()?;
        let (w, h) = self.size;
        ((info.width, info.height, info.color_type) == (w, h, png::ColorType::Grayscale)).then(|| {
            let rgba = alpha[..w as usize * h as usize].iter().flat_map(|&a| [255, 255, 255, a]).collect();
            Image::new(w, h, Arc::new(rgba))
        })
    }
}

/// Mattes as the renderer reads them, keeping the chunks it read last.
pub(crate) struct Mattes {
    dir: PathBuf,
    /// Chunks read, by path.
    chunks: HashMap<PathBuf, Arc<Chunk>>,
    /// The last mattes given, by file and frame, so a paused frame drawn again uploads nothing new.
    last: HashMap<(String, i64), (PathBuf, Image)>,
    /// What the person holds in the chunks read last, `None` where nothing was found.
    held: HashMap<PathBuf, Option<Arc<Vec<u8>>>>,
}

impl Mattes {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir, chunks: HashMap::new(), last: HashMap::new(), held: HashMap::new() }
    }

    /// Whether the clips of `source` show as recorded, as nobody is in them.
    pub(crate) fn nobody(&self, source: &str) -> bool {
        nobody(&self.dir, source)
    }

    /// The matte of the frame of `source` the decoder gave at `t_us` for source time `at_us`, white RGBA with the
    /// person in alpha, from the chunk of `at_us`, which export reads too. A frame that is not the one shown there,
    /// such as one late in playback, is looked for in its own chunk.
    pub(crate) fn alpha(&mut self, source: &str, at_us: i64, t_us: i64) -> Option<Image> {
        let key = file_key(source);
        let (shown, own) = (chunk_of(at_us), chunk_of(t_us));
        self.read(source, chunk_path(&self.dir, &key, shown), t_us, own != shown)
            .or_else(|| (own != shown).then(|| self.read(source, chunk_path(&self.dir, &key, own), t_us, false))?)
            .or_else(|| self.read(source, glance_path(&self.dir, &key, at_us), t_us, t_us != at_us))
    }

    /// The matte at `t_us` in one chunk, of exactly that frame when `exact`, else of the last one before it.
    fn read(&mut self, source: &str, path: PathBuf, t_us: i64, exact: bool) -> Option<Image> {
        let frame = (source.to_owned(), t_us);
        if let Some((p, alpha)) = self.last.get(&frame)
            && *p == path
        {
            return Some(alpha.clone());
        }
        if self.chunks.len() > KEPT_CHUNKS {
            self.chunks.clear();
        }
        let chunk = match self.chunks.get(&path) {
            Some(chunk) => chunk.clone(),
            None => {
                let Some(chunk) = Chunk::parsed(std::fs::read(&path).ok()?, MAGIC) else {
                    std::fs::remove_file(&path).ok();
                    return None;
                };
                let chunk = Arc::new(chunk);
                self.chunks.insert(path.clone(), chunk.clone());
                chunk
            }
        };
        let alpha = chunk.alpha(t_us, exact)?;
        if self.last.len() > KEPT_CHUNKS {
            self.last.clear();
        }
        self.last.insert(frame, (path, alpha.clone()));
        Some(alpha)
    }
}

impl Mattes {
    /// The person of the frame shown at `t_us` with what they hold, which fades from one look's to the next.
    pub(crate) fn with_held(&mut self, source: &str, t_us: i64, person: &Image) -> Image {
        let key = file_key(source);
        let look = t_us.max(0) / HELD_US;
        let into = (t_us - look * HELD_US) as f32 / HELD_US as f32 - 0.5;
        let other = if into < 0.0 { look - 1 } else { look + 1 };
        let share = into.abs();
        let Some(own) = self.held_at(&key, look) else { return person.clone() };
        let next = self.held_at(&key, other).unwrap_or_else(|| own.clone());
        let mut data = person.data.to_vec();
        if data.len() / 4 != own.len() || own.len() != next.len() {
            return person.clone();
        }
        for (k, px) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let held = own[k] as f32 * (1.0 - share) + next[k] as f32 * share;
            px[3] = px[3].max(held as u8);
        }
        Image::new(person.width, person.height, Arc::new(data))
    }

    fn held_at(&mut self, key: &str, look: i64) -> Option<Arc<Vec<u8>>> {
        let path = held_path(&self.dir, key, look);
        if let Some(found) = self.held.get(&path) {
            return found.clone();
        }
        let read = || {
            let bytes = std::fs::read(&path).ok()?;
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
            let mut alpha = vec![0; reader.output_buffer_size()?];
            let info = reader.next_frame(&mut alpha).ok()?;
            (info.color_type == png::ColorType::Grayscale && info.width.max(info.height) <= LONG_SIDE)
                .then(|| Arc::new(alpha))
        };
        let found = path.exists().then(read);
        if self.held.len() > KEPT_CHUNKS {
            self.held.clear();
        }
        // A chunk not looked at yet may be there for the next frame.
        if let Some(found) = &found {
            self.held.insert(path, found.clone());
        }
        found.flatten()
    }
}

/// The project with every background, cut out object, eye contact, stabilization and enhanced copy off, for what looks at where the picture changes
/// rather than how it is finished, so it needs nothing measured.
pub fn without_backgrounds(project: &Project) -> Project {
    let mut plain = project.clone();
    for clip in plain.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if let ClipContent::Media { background, eye_contact, stabilize, enhance, cutout, .. } = &mut clip.content {
            *background = crate::model::Background::None;
            *cutout = Cutout::None;
            *eye_contact = false;
            *stabilize = crate::model::Stabilize::None;
            *enhance = false;
        }
        if let ClipContent::Graphic { scene, .. } = &mut clip.content
            && let Some(three) = scene.get_mut("three").and_then(serde_json::Value::as_object_mut)
        {
            three.remove("front");
            if let Some(objects) = three.get_mut("objects") {
                crate::graphics::without_person(objects);
            }
        }
    }
    plain
}

/// Fails when a clip with a background shows a frame whose matte is not made yet, or one with a cut out object a frame it
/// is not followed to, or a clip with eye contact one
/// whose eyes are not measured yet (`crate::eyes`), or a stabilized one whose camera motion is not
/// (`crate::stabilize`), or an enhanced one a part whose copy is not made (`crate::enhance`), naming the file.
pub fn check(cache_dir: &Path, project: &Project) -> Result<()> {
    if let Some((asset, _)) = missing(cache_dir, project).first() {
        bail!("MATTE_MISSING: the person's outline in {} is not prepared yet", asset.name);
    }
    if let Some((asset, _)) = crate::object::missing(cache_dir, project).first() {
        bail!("OBJECT_MISSING: the object in {} is not followed yet", asset.name);
    }
    if let Some((asset, _)) = crate::eyes::missing(cache_dir, project).first() {
        bail!("EYES_MISSING: the eyes in {} are not measured yet", asset.name);
    }
    if let Some((asset, _)) = crate::stabilize::missing(cache_dir, project).first() {
        bail!("MOTION_MISSING: the camera motion in {} is not measured yet", asset.name);
    }
    if let Some((asset, _)) = crate::enhance::missing(cache_dir, project).first() {
        bail!("ENHANCE_MISSING: {} is not enhanced yet", asset.name);
    }
    Ok(())
}

/// Whether everything the person, object, eye and camera motion analyses and the enhanced clips of the project need is made, so
/// nothing waits for them.
pub fn prepared(cache_dir: &Path, project: &Project) -> bool {
    missing(cache_dir, project).is_empty()
        && crate::object::missing(cache_dir, project).is_empty()
        && crate::eyes::missing(cache_dir, project).is_empty()
        && crate::stabilize::missing(cache_dir, project).is_empty()
        && crate::enhance::missing(cache_dir, project).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lap_dog_stays_with_the_person_and_the_rim_of_their_hair_does_not() {
        let size = (200u32, 320u32);
        let at = |f: &dyn Fn(i32, i32) -> bool| -> Vec<u8> {
            (0..200 * 320).map(|k| if f(k % 200, k / 200) { 255 } else { 0 }).collect()
        };
        let head = |x: i32, y: i32, r: i32| (x - 100).pow(2) + (y - 80).pow(2) < r * r;
        let dog = |x: i32, y: i32| (60..150).contains(&x) && (220..280).contains(&y);
        let person = at(&|x, y| head(x, y, 50));
        let all = at(&|x, y| head(x, y, 54) || dog(x, y));
        let kept = solid_beside(&all, &person, size);
        let shown = |f: &dyn Fn(i32, i32) -> bool| kept.iter().zip(at(f)).filter(|(k, a)| **k > 127 && *a > 0).count();
        assert_eq!(shown(&|_, y| y < 150), 0, "the rim round the head is gone");
        assert!(shown(&dog) > 90 * 60 * 95 / 100, "{}", shown(&dog));
    }

    #[test]
    fn a_hand_lost_in_the_fur_is_filled_and_a_gap_beside_the_arm_is_not() {
        let size = (200u32, 320u32);
        let at = |f: &dyn Fn(i32, i32) -> bool| -> Vec<u8> {
            (0..200 * 320).map(|k| if f(k % 200, k / 200) { 255 } else { 0 }).collect()
        };
        let body = |x: i32, y: i32| (40..160).contains(&x) && y > 60;
        let dog = |x: i32, y: i32| (60..150).contains(&x) && (200..290).contains(&y);
        let hand = |x: i32, y: i32| (90..110).contains(&x) && (240..252).contains(&y);
        let gap = |x: i32, y: i32| (50..60).contains(&x) && (120..150).contains(&y);
        let person = at(&|x, y| body(x, y) && !dog(x, y) && !gap(x, y));
        let mut half_seen = person.clone();
        (0..200 * 320).filter(|&k| hand(k % 200, k / 200)).for_each(|k| half_seen[k as usize] = 200);
        let all = at(&|x, y| body(x, y) && !gap(x, y));
        let kept = solid_beside(&all, &half_seen, size);
        let least = |f: &dyn Fn(i32, i32) -> bool| {
            (0..200 * 320).filter(|k| f(k % 200, k / 200)).map(|k| kept[k as usize]).min().unwrap()
        };
        let most = (0..200 * 320).filter(|k| gap(k % 200, k / 200)).map(|k| kept[k as usize]).max().unwrap();
        assert!(least(&hand) > 230, "{}", least(&hand));
        assert_eq!(most, 0);
    }
}
