//! Pictures of tiles drawn by the renderer the preview and the export use: a caption style, an animation or another
//! look as clicking the tile would leave the project, small and in the canvas's shape. A thread of its own draws them
//! one after another, off the UI thread, and frees its renderer after a while without requests. A picture is kept by
//! what it shows, so a tile asked again for the same picture gets it at once.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use nuzky_analysis::CaptionGrouping;
use nuzky_engine::edit::{CaptionPreset, EditCmd, TimeRange, new_id};
use nuzky_engine::export::frame_time_us;
use nuzky_engine::model::{Animation, AssetKind, ClipContent, Project, TextStyle, Transform};
use nuzky_engine::speech::TimelineWord;
use nuzky_engine::{Pending, Renderer, Wait};
use nuzky_mcp::transcript;
use nuzky_session::transcripts::TranscriptStore;
use serde::{Deserialize, Serialize};

/// The look a caption style gives, as Generate takes it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileLook {
    pub style: TextStyle,
    pub anim_in: Option<Animation>,
    pub anim_out: Option<Animation>,
}

/// What a tile shows.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TileScene {
    /// The project with `cmds` applied, as clicking the tile would leave it, at `at_us`; pointed at, it plays from
    /// `from_us` to `until_us`.
    Edits { cmds: Vec<EditCmd>, at_us: i64, from_us: i64, until_us: i64 },
    /// The captions in `look` Generate would make with these limits, over the clips `clip_ids` or the whole video,
    /// at the one said at `at_us` or next. `said` stands in for the words of a project whose speech is not
    /// transcribed yet; a project without a picture shows them on Nuzky's own.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    Captions {
        look: Box<TileLook>,
        at_us: i64,
        max_words: Option<u8>,
        clip_ids: Option<Vec<String>>,
        said: Option<String>,
    },
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileRequest {
    pub scene: TileScene,
    /// Pixels across; the height follows the canvas.
    pub width: u32,
}

/// A tile's picture: a JPEG data URL, at `at_us` of the project it shows, as the export draws that frame. Pointed at,
/// `frames` pictures side by side, `fps` a second.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileFrame {
    pub url: String,
    pub at_us: i64,
    pub frames: u32,
    pub fps: f32,
}

/// The longest side a tile's picture is drawn at.
const MAX_SIDE: u32 = 960;
/// The longest side of each picture a tile plays: up to `MAX_MOTION_FRAMES` of them make one image.
const MAX_MOTION_SIDE: u32 = 480;
/// The longest a tile plays, and about how many pictures a second: as many as the smoothest of these that fits
/// `MAX_MOTION_FRAMES`, so a short move plays smoothly and a long one still draws quickly.
const MAX_MOTION_US: i64 = 4_000_000;
const MOTION_FPS: [u32; 2] = [30, 15];
const MAX_MOTION_FRAMES: i64 = 60;
/// How long a caption style tile plays: a caption and those after it.
const CAPTIONS_MOTION_US: i64 = 3_000_000;
/// When the second word over the stand-in picture is said.
const SAID_AT_US: i64 = 1_000_000;
/// About 40 MB of pictures are kept.
const KEPT_BYTES: usize = 40_000_000;
const IDLE: Duration = Duration::from_secs(30);

/// The thread that draws tiles, started with the first request and again when it is gone.
#[derive(Default)]
pub struct Tiles {
    worker: Mutex<Option<Sender<Job>>>,
}

struct Job {
    project: Project,
    store: TranscriptStore,
    cache: PathBuf,
    requests: Vec<Option<TileRequest>>,
    motion: bool,
    reply: Sender<Vec<Option<TileFrame>>>,
}

impl Tiles {
    /// Asks for the pictures of `requests` of `project` in order, the pictures a tile plays with `motion`; the answer
    /// arrives on the receiver once they are drawn, `None` for one that cannot be drawn, as of a missing file, or
    /// that is not a request, so one tile never takes the others down with it.
    pub fn draw(
        &self,
        project: Project,
        store: TranscriptStore,
        cache: PathBuf,
        requests: Vec<Option<TileRequest>>,
        motion: bool,
    ) -> Receiver<Vec<Option<TileFrame>>> {
        let (reply, answer) = mpsc::channel();
        let mut job = Some(Job { project, store, cache, requests, motion, reply });
        let mut worker = self.worker.lock().unwrap();
        for _ in 0..2 {
            let sender = worker.get_or_insert_with(spawn_worker);
            match sender.send(job.take().expect("the job is sent once")) {
                Ok(()) => break,
                // The worker is gone; start another one with the same job.
                Err(mpsc::SendError(back)) => {
                    job = Some(back);
                    *worker = None;
                }
            }
        }
        answer
    }

    /// Lets go of the renderer and the pictures kept, once what was asked before is drawn; the next request starts anew.
    pub fn forget(&self) {
        *self.worker.lock().unwrap() = None;
    }
}

fn spawn_worker() -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    let spawned = std::thread::Builder::new().name("nuzky-tiles".into()).spawn(move || {
        let mut worker = Worker::default();
        loop {
            let job = match rx.recv_timeout(IDLE) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    worker.renderer = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let out = worker.job(&job);
            let _ = job.reply.send(out);
        }
    });
    if let Err(error) = spawned {
        log::error!("Cannot start the tile renderer: {error}");
    }
    tx
}

/// What a tile draws: the project, the frame of its still and the stretch it plays, and a key for all of it.
struct Shot {
    project: Project,
    at_us: i64,
    from_us: i64,
    until_us: i64,
    key: u64,
}

/// Whose words a caption tile shows: those of the selected clips, or the ones that stand in for them.
type WordsOf = (Option<Vec<String>>, Option<String>);

/// Words to make captions from, with the project they are said in.
struct Words {
    project: Project,
    words: Vec<TimelineWord>,
    keys: Vec<bool>,
    /// Words on Nuzky's own picture start at a fixed place, not at the playhead.
    at_us: Option<i64>,
    /// Where Generate would caption: the selected clips, or the whole video.
    ranges: Option<Vec<TimeRange>>,
    /// The language of the speech, once it is known.
    language: Option<String>,
    seed: u64,
}

#[derive(Default)]
struct Worker {
    renderer: Option<Renderer>,
    kept: HashMap<u64, TileFrame>,
    order: VecDeque<u64>,
    bytes: usize,
    /// Which words of a transcript are key, by its `word_key`; finding them reads the sound.
    keys: Option<(String, Vec<bool>)>,
    /// When the renderer last failed to start, so the tiles after it do not each wait for it to fail again.
    failed: Option<Instant>,
}

impl Worker {
    fn job(&mut self, job: &Job) -> Vec<Option<TileFrame>> {
        // Person outlines made since a frame was drawn change it, as they do the preview's.
        let (mattes, eyes, motion, copies) = (
            nuzky_engine::matte::missing(&job.cache, &job.project),
            nuzky_engine::eyes::missing(&job.cache, &job.project),
            nuzky_engine::stabilize::missing(&job.cache, &job.project),
            nuzky_engine::enhance::missing(&job.cache, &job.project),
        );
        let waiting: usize = mattes.iter().chain(&eyes).chain(&motion).chain(&copies).map(|(_, c)| c.len()).sum();
        let objects: usize = nuzky_engine::object::missing(&job.cache, &job.project)
            .iter()
            .map(|(asset, tracks)| nuzky_engine::object::chunks_left(&job.cache, asset, tracks))
            .sum();
        let waiting = waiting + objects;
        let base = hash(&(serde_json::to_vec(&job.project).unwrap_or_default(), waiting));
        let mut words: HashMap<WordsOf, Option<Words>> = HashMap::new();
        job.requests
            .iter()
            .map(|request| {
                let request = request.as_ref()?;
                let shot = match &request.scene {
                    TileScene::Edits { cmds, at_us, from_us, until_us } => {
                        edits_shot(&job.project, waiting, cmds, *at_us, (*from_us, *until_us))
                    }
                    TileScene::Captions { look, at_us, max_words, clip_ids, said } => {
                        let stand_in = (said.as_deref().unwrap_or(SAID), *at_us);
                        let words = words
                            .entry((clip_ids.clone(), said.clone()))
                            .or_insert_with(|| {
                                self.words(&job.project, base, &job.store, &job.cache, clip_ids.as_deref(), stand_in)
                                    .inspect_err(|e| log::warn!("No words for caption tiles: {e:#}"))
                                    .ok()
                            })
                            .as_ref();
                        words.context("no words").and_then(|words| {
                            let grouping = crate::speech::grouping(&words.project, *max_words);
                            captions_shot(words, look, *at_us, grouping, clip_ids.as_deref())
                        })
                    }
                };
                shot.and_then(|shot| self.picture(&shot, request.width, job.motion, &job.cache))
                    .inspect_err(|e| log::warn!("A tile picture cannot be drawn: {e:#}"))
                    .ok()
            })
            .collect()
    }

    /// The project's words when it has a picture and Generate would caption it from transcripts already there, over
    /// the clips `clip_ids` or the whole video, else the words of `stand_in`, or `SAID`, said at its time over that picture,
    /// else `SAID` on Nuzky's own picture in a project of its canvas.
    fn words(
        &mut self,
        project: &Project,
        base: u64,
        store: &TranscriptStore,
        cache: &Path,
        clip_ids: Option<&[String]>,
        (said_instead, at_us): (&str, i64),
    ) -> Result<Words> {
        if has_picture(project) {
            let derived = transcript::derive(project, store)?;
            let scope = crate::speech::caption_scope(project, clip_ids).ok().filter(|scope| scope.ready(&derived));
            let said = |t: i64, ranges: &Option<Vec<TimeRange>>| {
                ranges.as_ref().is_none_or(|ranges| ranges.iter().any(|r| r.start_us <= t && t < r.end_us))
            };
            if let Some(scope) = scope
                && derived.words.iter().any(|w| said(w.start_us, &scope.ranges))
            {
                let key = transcript::word_key(project, &derived.words);
                let keys = match &self.keys {
                    Some((known, keys)) if *known == key => keys.clone(),
                    _ => {
                        let energy =
                            nuzky_analysis::prepared_word_energy(project, &derived.words, &derived.sources, cache)
                                .unwrap_or_else(|_| vec![Default::default(); derived.words.len()]);
                        let keys = nuzky_analysis::key_words(&derived.words, &energy);
                        self.keys = Some((key.clone(), keys.clone()));
                        keys
                    }
                };
                let seed = hash(&(base, key));
                return Ok(Words {
                    project: project.clone(),
                    language: transcript::spoken_language(&derived),
                    words: derived.caption_words(),
                    keys,
                    at_us: None,
                    ranges: scope.ranges,
                    seed,
                });
            }
            let (words, keys) = crate::pauses::stand_in_words(project, said_instead, at_us);
            if !words.is_empty() {
                return Ok(Words {
                    project: project.clone(),
                    words,
                    keys,
                    at_us: None,
                    ranges: None,
                    language: None,
                    seed: hash(&(base, said_instead, at_us)),
                });
            }
        }
        picture_words(project, cache)
    }

    /// The tile's picture, drawn unless one of the same shot at this size is kept.
    fn picture(&mut self, shot: &Shot, width: u32, motion: bool, cache: &Path) -> Result<TileFrame> {
        let (w, h) = size(&shot.project, width, if motion { MAX_MOTION_SIDE } else { MAX_SIDE });
        let key = hash(&(shot.key, w, h, motion));
        if let Some(kept) = self.kept.get(&key) {
            return Ok(kept.clone());
        }
        let frame =
            catch_unwind(AssertUnwindSafe(|| self.render(shot, (w, h), motion, cache))).unwrap_or_else(|_| {
                // The renderer may have stopped half way through a frame, so the next one starts fresh.
                self.renderer = None;
                Err(anyhow!("the renderer failed"))
            })?;
        self.keep(key, frame.clone());
        Ok(frame)
    }

    fn render(&mut self, shot: &Shot, (w, h): (u32, u32), motion: bool, cache: &Path) -> Result<TileFrame> {
        if self.renderer.is_none() {
            if self.failed.is_some_and(|at| at.elapsed() < IDLE) {
                bail!("the tile renderer could not start");
            }
            let mut renderer = Renderer::new()
                .inspect_err(|_| self.failed = Some(Instant::now()))
                .context("Starting the tile renderer")?;
            renderer.use_proxies(cache.to_path_buf());
            // A clip whose person is not found yet shows as recorded, as in the preview.
            renderer.use_mattes(cache.to_path_buf(), Pending::Original);
            // A plugin effect that holds the GPU longer is dropped, as in the preview.
            renderer.set_gpu_timeout(Duration::from_secs(2));
            self.renderer = Some(renderer);
        }
        let renderer = self.renderer.as_mut().expect("the renderer was just made");
        let project = &shot.project;
        let times = if motion { motion_times(project, shot.from_us, shot.until_us) } else { vec![shot.at_us] };
        let count = times.len() as u32;
        let mut sprite = vec![0; (w * count * h * 4) as usize];
        let row = w as usize * 4;
        for (i, &t) in times.iter().enumerate() {
            let rgba = renderer.render(project, t, w, h, Wait::Exact, false)?;
            for y in 0..h as usize {
                let at = (y * (w * count) as usize + i * w as usize) * 4;
                sprite[at..at + row].copy_from_slice(&rgba[y * row..(y + 1) * row]);
            }
        }
        // Many small pictures side by side take a lower quality than one picture alone.
        let quality = if motion { 6 } else { 3 };
        let jpeg = nuzky_engine::thumbnail::jpeg(&sprite, w * count, h, quality)?;
        let step = step(project, shot.until_us - shot.from_us);
        let fps = if motion { project.canvas.fps.max(1) as f32 / step as f32 } else { 0.0 };
        Ok(TileFrame {
            url: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)),
            at_us: shot.at_us,
            frames: count,
            fps,
        })
    }

    fn keep(&mut self, key: u64, frame: TileFrame) {
        self.bytes += frame.url.len();
        self.kept.insert(key, frame);
        self.order.push_back(key);
        while self.bytes > KEPT_BYTES
            && let Some(old) = self.order.pop_front()
        {
            if let Some(frame) = self.kept.remove(&old) {
                self.bytes -= frame.url.len();
            }
        }
    }
}

fn hash(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The picture's size for a tile `width` pixels across, in the canvas's shape, at most `side` on its longer side, both
/// even.
fn size(project: &Project, width: u32, side: u32) -> (u32, u32) {
    let (cw, ch) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let w = (width.clamp(32, side) as f32).min(side as f32 * cw / ch);
    let even = |v: f32| ((v / 2.0).round() as u32 * 2).max(16);
    (even(w), even(w * ch / cw))
}

/// The index of the export's first frame at or after `t_us`.
fn frame_from(t_us: i64, fps: u32) -> u64 {
    let index = (t_us.max(0) as f64 * fps as f64 / 1e6).floor() as u64;
    if frame_time_us(index, fps) >= t_us { index } else { index + 1 }
}

/// The export's first frame at or after `t_us`, so a tile shows a frame the export draws and never one before what it
/// is about; the last frame for a time past the end.
fn on_frame(project: &Project, t_us: i64) -> i64 {
    let fps = project.canvas.fps.max(1);
    let end = project.duration_us();
    let t = frame_time_us(frame_from(t_us, fps), fps);
    if end > 0 && t >= end { frame_time_us(frame_from(end, fps).saturating_sub(1), fps) } else { t }
}

/// How many of the project's frames a tile's motion of `length_us` steps over (`MOTION_FPS`).
fn step(project: &Project, length_us: i64) -> u64 {
    let length_us = length_us.clamp(0, MAX_MOTION_US);
    let fits = |fps: &&u32| length_us * i64::from(**fps) <= MAX_MOTION_FRAMES * 1_000_000;
    let fps = MOTION_FPS.iter().find(fits).unwrap_or(&MOTION_FPS[1]);
    u64::from(project.canvas.fps.max(1).div_ceil(*fps))
}

/// The export's frames a tile plays from `from_us` to `until_us`, at most `MAX_MOTION_US` of them.
fn motion_times(project: &Project, from_us: i64, until_us: i64) -> Vec<i64> {
    let fps = project.canvas.fps.max(1);
    let end = project.duration_us().max(1);
    let from = from_us.clamp(0, end - 1);
    let until = until_us.clamp(from, (from + MAX_MOTION_US).min(end));
    let first = frame_from(from, fps);
    let times: Vec<i64> = (first..)
        .step_by(step(project, until_us - from_us) as usize)
        .map(|n| frame_time_us(n, fps))
        .take_while(|&t| t < until)
        .collect();
    if times.is_empty() { vec![on_frame(project, from)] } else { times }
}

/// The key names the project after `cmds`, not the edits: once one tile of a list is chosen, the others would leave the
/// project as they would have before, so their pictures stay.
fn edits_shot(base: &Project, waiting: usize, cmds: &[EditCmd], at_us: i64, window: (i64, i64)) -> Result<Shot> {
    let project = crate::timeline::with_edits(base, cmds.to_vec())?;
    let effects = nuzky_engine::plugin_effects::stamp(&project);
    let key = hash(&(waiting, serde_json::to_vec(&project)?, effects, at_us, window));
    let at_us = on_frame(&project, at_us);
    Ok(Shot { project, at_us, from_us: window.0, until_us: window.1, key })
}

/// The project shows a video or picture somewhere.
fn has_picture(project: &Project) -> bool {
    project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).any(|clip| match &clip.content {
        ClipContent::Media { asset_id, .. } => project.asset(asset_id).is_some_and(|a| a.kind != AssetKind::Audio),
        _ => false,
    })
}

/// The picture a caption style shows on while the project has none, and the words said over it.
const PICTURE: &[u8] = include_bytes!("../../../assets/captions/tile.jpg");
const SAID: &str = "Your words here";

/// `PICTURE` filling a project of `project`'s canvas, with `SAID` around `SAID_AT_US`. `cache` keeps the picture's file.
fn picture_words(project: &Project, cache: &Path) -> Result<Words> {
    let path = cache.join("caption-tile.jpg");
    if std::fs::metadata(&path).map_or(0, |m| m.len()) != PICTURE.len() as u64 {
        nuzky_mcp::sounds::publish(&path, |file| Ok(std::io::Write::write_all(file, PICTURE)?))?;
    }
    let asset = nuzky_engine::media::probe(&path, new_id())?;
    let mut scene = Project::new("Caption style");
    scene.canvas = project.canvas.clone();
    scene.canvas.background = "#000000".into();
    scene.canvas.background_blur = 0.0;
    let fitted = nuzky_engine::layout::fitted(&scene.canvas, &asset);
    let cover = (scene.canvas.width as f32 / fitted[0]).max(scene.canvas.height as f32 / fitted[1]);
    scene.apply(EditCmd::AddAssets { assets: vec![asset.clone()] })?;
    let added = scene.apply(EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some(0), track_id: None })?;
    let clip_id = added.select.first().context("the picture was not added")?.clone();
    let fill: EditCmd = serde_json::from_value(serde_json::json!({
        "type": "updateClip",
        "clipId": clip_id,
        "transform": Transform { scale: cover, ..Transform::default() },
    }))?;
    scene.apply(fill)?;
    let (words, keys) = crate::pauses::stand_in_words(&scene, SAID, SAID_AT_US);
    let seed = hash(&("picture", serde_json::to_vec(&scene.canvas).unwrap_or_default()));
    Ok(Words { project: scene, words, keys, at_us: Some(SAID_AT_US), ranges: None, language: None, seed })
}

/// The captions Generate would make, all of them so they group as Generate groups them, keeping only those the tile
/// shows and plays: from the one said at `at_us` or next. With `clip_ids` only over those clips, as Generate for them.
fn captions_shot(
    words: &Words,
    look: &TileLook,
    at_us: i64,
    grouping: CaptionGrouping,
    clip_ids: Option<&[String]>,
) -> Result<Shot> {
    let at_us = words.at_us.unwrap_or(at_us);
    let preset = CaptionPreset {
        name: String::new(),
        style: look.style.clone(),
        anim_in: look.anim_in,
        anim_out: look.anim_out,
    };
    let (cmd, _) = transcript::caption_edit_in(
        &words.words,
        &words.keys,
        &words.project,
        transcript::in_language(preset, words.language.clone()),
        grouping,
        words.ranges.as_deref(),
        Default::default(),
    )?;
    // All of them, so the captions are the clips Generate leaves, merged where the engine merges them.
    let mut project = words.project.clone();
    project.apply(cmd)?;
    let captions: Vec<_> = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips).collect();
    let caption = captions
        .iter()
        .filter(|c| c.end_us() > at_us)
        .min_by_key(|c| c.start_us)
        .or_else(|| captions.iter().max_by_key(|c| c.start_us))
        .copied()
        .context("no caption was made")?;
    let (from, until) = (caption.start_us, caption.start_us + CAPTIONS_MOTION_US);
    let still = still_time(caption, look.anim_in, look.anim_out, project.frame_duration_us());
    let key = hash(&(
        words.seed,
        from,
        serde_json::to_vec(&(&look.style, look.anim_in, look.anim_out, clip_ids)).unwrap_or_default(),
        grouping.max_words,
        grouping.max_chars,
    ));
    let at_us = frame_in(project.canvas.fps.max(1), still, caption.start_us, caption.end_us());
    Ok(Shot { project, at_us, from_us: from, until_us: until, key })
}

/// The export's frame nearest `t_us` among those that show `start_us..end_us`, the first at or after `t_us` when one
/// does, so a caption a frame long is still the one shown; `t_us` on its own frame when none does.
fn frame_in(fps: u32, t_us: i64, start_us: i64, end_us: i64) -> i64 {
    let (first, after) = (frame_from(start_us, fps), frame_from(end_us, fps));
    if first >= after {
        return frame_time_us(frame_from(t_us, fps), fps);
    }
    frame_time_us(frame_from(t_us, fps).clamp(first, after - 1), fps)
}

/// When a caption shows settled: past its entry and before its exit, in the middle of its second word, which
/// karaoke lights, or of its first; at the end of its last one when its words fade in.
fn still_time(
    caption: &nuzky_engine::model::Clip,
    anim_in: Option<Animation>,
    anim_out: Option<Animation>,
    frame_us: f64,
) -> i64 {
    let (words, fading) = match &caption.content {
        ClipContent::Text { words, style, .. } => (words.as_slice(), style.word_fade),
        _ => (&[][..], false),
    };
    let said = match words.last().filter(|_| fading) {
        Some(last) => Some(caption.start_us + last.end_us),
        None => words.get(1).or(words.first()).map(|w| caption.start_us + (w.start_us + w.end_us) / 2),
    };
    let low = caption.start_us + anim_in.map_or(0, |a| a.duration_us);
    let high = caption.end_us() - anim_out.map_or(0, |a| a.duration_us) - frame_us.ceil() as i64;
    let middle = caption.start_us + caption.duration_us / 2;
    if low > high { middle } else { said.unwrap_or(middle).clamp(low, high) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_is_the_first_export_frame_at_or_after_its_moment() {
        for fps in [24, 25, 30, 60] {
            for n in 0..200 {
                let at = frame_time_us(n, fps);
                assert_eq!(frame_from(at, fps), n, "{fps} fps frame {n}");
                assert_eq!(frame_from(at + 1, fps), n + 1, "{fps} fps just after frame {n}");
            }
        }
    }
}
