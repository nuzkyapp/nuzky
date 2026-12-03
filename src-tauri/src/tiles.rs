//! Pictures of tiles drawn by the renderer the preview and the export use: a caption style, an animation or another
//! look as clicking the tile would leave the project, small and in the canvas's shape. A thread of its own draws them
//! one after another, off the UI thread, and frees its renderer after a while without requests. A picture is kept by
//! what it shows, so a tile asked again for the same picture gets it at once.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use nuzky_analysis::CaptionGrouping;
use nuzky_engine::edit::{CaptionPreset, EditCmd, TimeRange};
use nuzky_engine::export::frame_time_us;
use nuzky_engine::model::{Animation, AssetKind, ClipContent, Project, TextStyle, Thumbnail, Transform};
use nuzky_engine::speech::TimelineWord;
use nuzky_engine::{Pending, Renderer, Wait};
use nuzky_mcp::transcript;
use nuzky_session::transcripts::TranscriptStore;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{AppState, CmdResult, err};

/// The look a caption style gives, as Generate takes it.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileLook {
    pub style: TextStyle,
    pub anim_in: Option<Animation>,
    pub anim_out: Option<Animation>,
}

/// What a tile shows.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TileScene {
    /// The project with `cmds` applied, as clicking the tile would leave it, at `at_us`; pointed at, it plays from
    /// `from_us` to `until_us`, sped up to 4 s when longer. A setAnimation for the clip `added` goes to the clip the
    /// command before it added, as a new text's animations do.
    Edits { cmds: Vec<EditCmd>, at_us: i64, from_us: i64, until_us: i64 },
    /// As `Edits`, over the sample video filling a project of the canvas, whose clip is `sample`: a look's tile while
    /// there is no clip of the user's to show it on.
    Sample { cmds: Vec<EditCmd>, at_us: i64, from_us: i64, until_us: i64 },
    /// The cover with `draft` in place of its cover of that format, as the cover's export draws it.
    Cover { draft: Thumbnail },
    /// The captions in `look` Generate would make with these limits, over the clips `clip_ids` or the whole video,
    /// at the one said at `at_us` or next; the sample video and its words when the project has no picture or no
    /// transcript.
    #[cfg_attr(test, ts(optional_fields = nullable))]
    Captions {
        look: Box<TileLook>,
        at_us: i64,
        max_words: Option<u8>,
        max_chars: Option<u8>,
        clip_ids: Option<Vec<String>>,
    },
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileRequest {
    pub scene: TileScene,
    /// Pixels across; the height follows the canvas.
    pub width: u32,
}

/// A tile's picture: a JPEG data URL, at `at_us` of the project it shows, as the export draws that frame. Pointed at,
/// `frames` pictures side by side, `fps` a second.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileFrame {
    pub url: String,
    pub at_us: i64,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: f32,
}

/// The longest side a tile's picture is drawn at.
const MAX_SIDE: u32 = 480;
/// The longest a tile plays, and about how many pictures a second it plays.
const MAX_MOTION_US: i64 = 4_000_000;
const MOTION_FPS: u32 = 15;
/// How long a caption style tile plays: a caption and those after it.
const CAPTIONS_MOTION_US: i64 = 3_000_000;
/// Where the sample video's tile is: "spotlight effect", the first words long enough to show a style.
const SAMPLE_AT_US: i64 = 590_000;
/// The sample video's clip in a `Sample` scene, and the clip a command before added in an `Edits` scene.
const SAMPLE_CLIP: &str = "sample";
const ADDED_CLIP: &str = "added";
/// About 40 MB of pictures are kept.
const KEPT_BYTES: usize = 40_000_000;
const IDLE: Duration = Duration::from_secs(30);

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

/// The still pictures of `requests` (`TileRequest`s), in order; `None` for one that cannot be drawn, as of a missing
/// file, or that is not a request, so one tile never takes the others down with it.
#[tauri::command]
pub async fn tile_frames(
    app: AppHandle,
    requests: Vec<serde_json::Value>,
    expected_epoch: Option<String>,
) -> CmdResult<Vec<Option<TileFrame>>> {
    let requests = requests
        .into_iter()
        .map(|r| serde_json::from_value(r).inspect_err(|e| log::warn!("Not a tile request: {e}")).ok())
        .collect();
    draw(&app, requests, false, expected_epoch.as_deref()).await
}

/// The pictures a tile plays while pointed at.
#[tauri::command]
pub async fn tile_motion(
    app: AppHandle,
    request: TileRequest,
    expected_epoch: Option<String>,
) -> CmdResult<Option<TileFrame>> {
    Ok(draw(&app, vec![Some(request)], true, expected_epoch.as_deref()).await?.pop().flatten())
}

async fn draw(
    app: &AppHandle,
    requests: Vec<Option<TileRequest>>,
    motion: bool,
    expected_epoch: Option<&str>,
) -> CmdResult<Vec<Option<TileFrame>>> {
    let state = app.state::<AppState>();
    let (project, store) = {
        let current = crate::lock_session(&state.session, expected_epoch)?;
        (current.host.session.state().map_err(err)?.project, current.host.transcripts.clone())
    };
    let (reply, answer) = mpsc::channel();
    let mut job = Some(Job { project, store, cache: state.cache_dir.clone(), requests, motion, reply });
    {
        let mut worker = state.tiles.worker.lock().unwrap();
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
    }
    tauri::async_runtime::spawn_blocking(move || {
        answer.recv().map_err(|_| "Tile pictures could not be drawn".to_owned())
    })
    .await
    .map_err(err)?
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
                    worker.covers = None;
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

/// Words to make captions from, with the project they are said in.
struct Words {
    project: Project,
    words: Vec<TimelineWord>,
    keys: Vec<bool>,
    /// The sample's words start at a fixed place, not at the playhead.
    at_us: Option<i64>,
    /// Where Generate would caption: the selected clips, or the whole video.
    ranges: Option<Vec<TimeRange>>,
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
    /// The renderer of cover tiles, the one the cover editor uses, which keeps the cover's frame between them.
    covers: Option<crate::cover::Covers>,
    /// The LUT library's files when the last tiles were drawn.
    luts: Vec<std::ffi::OsString>,
}

impl Worker {
    fn job(&mut self, job: &Job) -> Vec<Option<TileFrame>> {
        // Person outlines made since a frame was drawn change it, as they do the preview's, and so does a LUT imported or
        // moved to the Trash.
        let waiting: usize = nuzky_engine::matte::missing(&job.cache, &job.project).iter().map(|(_, c)| c.len()).sum();
        let luts = luts();
        if luts != self.luts {
            // The cover's renderer keeps the frame it drew, LUTs and all.
            self.covers = None;
            self.luts.clone_from(&luts);
        }
        let base = hash(&(serde_json::to_vec(&job.project).unwrap_or_default(), waiting, luts));
        let mut words: HashMap<Option<Vec<String>>, Option<Words>> = HashMap::new();
        let mut sample: Option<Option<(Project, u64)>> = None;
        let mut frames = Vec::with_capacity(job.requests.len());
        for request in &job.requests {
            let Some(request) = request else {
                frames.push(None);
                continue;
            };
            let shot = match &request.scene {
                TileScene::Edits { cmds, at_us, from_us, until_us } => {
                    edits_shot(&job.project, base, cmds, *at_us, (*from_us, *until_us))
                }
                TileScene::Sample { cmds, at_us, from_us, until_us } => sample
                    .get_or_insert_with(|| {
                        sample_scene(&job.project, &job.store)
                            .inspect_err(|e| log::warn!("No sample video for tiles: {e:#}"))
                            .ok()
                    })
                    .as_ref()
                    .context("no sample video")
                    .and_then(|(scene, seed)| edits_shot(scene, *seed, cmds, *at_us, (*from_us, *until_us))),
                TileScene::Captions { look, at_us, max_words, max_chars, clip_ids } => {
                    let words = words
                        .entry(clip_ids.clone())
                        .or_insert_with(|| {
                            self.words(&job.project, base, &job.store, &job.cache, clip_ids.as_deref())
                                .inspect_err(|e| log::warn!("No words for caption tiles: {e:#}"))
                                .ok()
                        })
                        .as_ref();
                    words.context("no words").and_then(|words| {
                        let grouping = crate::jobs::grouping(*max_words, *max_chars);
                        captions_shot(words, look, *at_us, grouping, clip_ids.as_deref())
                    })
                }
                TileScene::Cover { draft } => {
                    frames.push(
                        self.cover(&job.project, base, draft, request.width, &job.cache)
                            .inspect_err(|e| log::warn!("A cover tile cannot be drawn: {e:#}"))
                            .ok(),
                    );
                    continue;
                }
            };
            frames.push(
                shot.and_then(|shot| self.picture(&shot, request.width, job.motion, &job.cache))
                    .inspect_err(|e| log::warn!("A tile picture cannot be drawn: {e:#}"))
                    .ok(),
            );
        }
        frames
    }

    /// The cover with `draft` in its place, drawn by the cover's renderer as its export draws it; still, also pointed
    /// at. Not kept while the person it cuts out is not found yet, so it shows them once they are.
    fn cover(
        &mut self,
        project: &Project,
        base: u64,
        draft: &Thumbnail,
        width: u32,
        cache: &Path,
    ) -> Result<TileFrame> {
        let (fw, fh) = draft.format.size();
        let width = width.clamp(32, MAX_SIDE).min(MAX_SIDE * fw / fh.max(1));
        let key = hash(&("cover", base, serde_json::to_vec(draft).unwrap_or_default(), width));
        if let Some(kept) = self.kept.get(&key) {
            return Ok(kept.clone());
        }
        let mut project = project.clone();
        project.thumbnails.retain(|t| t.format != draft.format);
        project.thumbnails.push(draft.clone());
        nuzky_session::validate(&project)?;
        let covers = self.covers.get_or_insert_default();
        let drawn = catch_unwind(AssertUnwindSafe(|| covers.view(&project, draft.format, width, true, cache)));
        let (view, rgba) = drawn.unwrap_or_else(|_| {
            self.covers = None;
            Err(anyhow!("the cover renderer failed"))
        })?;
        let jpeg = nuzky_engine::thumbnail::jpeg(&rgba, view.width, view.height, 3)?;
        let frame = TileFrame {
            url: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)),
            at_us: draft.time_us,
            width: view.width,
            height: view.height,
            frames: 1,
            fps: 0.0,
        };
        if !view.mask_missing {
            self.keep(key, frame.clone());
        }
        Ok(frame)
    }

    /// The project's words when it has a picture and Generate would caption it from transcripts already there, over
    /// the clips `clip_ids` or the whole video, else the sample's in a project of its canvas.
    fn words(
        &mut self,
        project: &Project,
        base: u64,
        store: &TranscriptStore,
        cache: &Path,
        clip_ids: Option<&[String]>,
    ) -> Result<Words> {
        if has_picture(project) {
            let derived = transcript::derive(project, store)?;
            let scope = crate::jobs::caption_scope(project, clip_ids).ok().filter(|scope| scope.ready(&derived));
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
                    words: derived.words,
                    keys,
                    at_us: None,
                    ranges: scope.ranges,
                    seed,
                });
            }
        }
        sample_words(project, store)
    }

    /// The tile's picture, drawn unless one of the same shot at this size is kept.
    fn picture(&mut self, shot: &Shot, width: u32, motion: bool, cache: &Path) -> Result<TileFrame> {
        let (w, h) = size(&shot.project, width);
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
        let (times, fps) =
            if motion { motion_times(project, shot.from_us, shot.until_us) } else { (vec![shot.at_us], 0.0) };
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
        Ok(TileFrame {
            url: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)),
            at_us: shot.at_us,
            width: w,
            height: h,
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

/// The files of the LUT library, which name their contents.
fn luts() -> Vec<std::ffi::OsString> {
    let dir = nuzky_engine::color::luts_dir().and_then(|dir| std::fs::read_dir(dir).ok());
    let mut names: Vec<_> = dir.into_iter().flatten().filter_map(|e| e.ok().map(|e| e.file_name())).collect();
    names.sort();
    names
}

fn hash(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The picture's size for a tile `width` pixels across, in the canvas's shape, both even.
fn size(project: &Project, width: u32) -> (u32, u32) {
    let (cw, ch) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let w = (width.clamp(32, MAX_SIDE) as f32).min(MAX_SIDE as f32 * cw / ch);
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

/// How many of the project's frames a tile's motion steps over, so it plays about `MOTION_FPS` pictures a second.
fn step(project: &Project) -> u64 {
    (project.canvas.fps.max(1) as u64).div_ceil(MOTION_FPS as u64).max(1)
}

/// The export's frames a tile plays from `from_us` to `until_us`, and how many a second: about `MOTION_FPS`, or for a
/// stretch longer than `MAX_MOTION_US`, as a Motion preset's whole clip, as many spread over all of it, so it plays
/// sped up in that time.
fn motion_times(project: &Project, from_us: i64, until_us: i64) -> (Vec<i64>, f32) {
    let fps = project.canvas.fps.max(1);
    let end = project.duration_us().max(1);
    let from = from_us.clamp(0, end - 1);
    let until = until_us.clamp(from, end);
    let first = frame_from(from, fps);
    if until - from > MAX_MOTION_US {
        let count = (MAX_MOTION_US * MOTION_FPS as i64 / 1_000_000) as u64;
        let last = frame_from(until, fps).saturating_sub(1).max(first);
        let mut frames: Vec<u64> = (0..count).map(|i| first + (last - first) * i / (count - 1)).collect();
        frames.dedup();
        let rate = frames.len() as f32 * 1e6 / MAX_MOTION_US as f32;
        return (frames.into_iter().map(|n| frame_time_us(n, fps)).collect(), rate);
    }
    let times: Vec<i64> =
        (first..).step_by(step(project) as usize).map(|n| frame_time_us(n, fps)).take_while(|&t| t < until).collect();
    let rate = fps as f32 / step(project) as f32;
    (if times.is_empty() { vec![on_frame(project, from)] } else { times }, rate)
}

fn edits_shot(base: &Project, seed: u64, cmds: &[EditCmd], at_us: i64, window: (i64, i64)) -> Result<Shot> {
    let mut project = base.clone();
    let applied = catch_unwind(AssertUnwindSafe(|| {
        let mut added: Option<String> = None;
        for mut cmd in cmds.iter().cloned() {
            if let (EditCmd::SetAnimation { clip_id, .. }, Some(id)) = (&mut cmd, &added)
                && clip_id == ADDED_CLIP
            {
                clip_id.clone_from(id);
            }
            if let Some(id) = project.apply(cmd)?.select.into_iter().next() {
                added = Some(id);
            }
        }
        nuzky_session::validate(&project)
    }));
    match applied {
        Ok(result) => result?,
        Err(_) => bail!("the edits failed"),
    }
    let key = hash(&(seed, serde_json::to_vec(cmds).unwrap_or_default(), at_us, window));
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

/// The sample video filling a project of `project`'s canvas, with its words.
fn sample_words(project: &Project, store: &TranscriptStore) -> Result<Words> {
    let (scene, seed) = sample_scene(project, store)?;
    let derived = transcript::derive(&scene, store)?;
    let keys = nuzky_analysis::key_words(&derived.words, &vec![Default::default(); derived.words.len()]);
    Ok(Words { project: scene, words: derived.words, keys, at_us: Some(SAMPLE_AT_US), ranges: None, seed })
}

/// The sample video filling a project of `project`'s canvas as its clip `SAMPLE_CLIP`, with a key of what it shows.
fn sample_scene(project: &Project, store: &TranscriptStore) -> Result<(Project, u64)> {
    static ASSET: Mutex<Option<nuzky_engine::model::Asset>> = Mutex::new(None);
    let asset = {
        let mut kept = ASSET.lock().unwrap();
        match kept.as_ref() {
            Some(asset) if Path::new(&asset.path).is_file() => asset.clone(),
            _ => {
                let data = nuzky_engine::data_dir().context("Nuzky has no folder for its data")?;
                kept.insert(crate::sample::install(&data, store)?).clone()
            }
        }
    };
    let mut scene = Project::new("Sample video");
    scene.canvas = project.canvas.clone();
    scene.canvas.background = "#000000".into();
    scene.canvas.background_blur = 0.0;
    let fitted = nuzky_engine::layout::fitted(&scene.canvas, &asset);
    let cover = (scene.canvas.width as f32 / fitted[0]).max(scene.canvas.height as f32 / fitted[1]);
    scene.apply(EditCmd::AddAssets { assets: vec![asset.clone()] })?;
    let added = scene.apply(EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some(0), track_id: None })?;
    let clip_id = added.select.first().context("the sample clip was not added")?.clone();
    // A name the tile's edits can give before the clip exists; the scene is the tile's own and never saved.
    let clip = scene.tracks.iter_mut().flat_map(|t| &mut t.clips).find(|c| c.id == clip_id);
    clip.context("the sample clip was not added")?.id = SAMPLE_CLIP.into();
    let fill: EditCmd = serde_json::from_value(serde_json::json!({
        "type": "updateClip",
        "clipId": SAMPLE_CLIP,
        "transform": Transform { scale: cover, ..Transform::default() },
    }))?;
    scene.apply(fill)?;
    let seed = hash(&("sample", serde_json::to_vec(&scene.canvas).unwrap_or_default(), &asset.path));
    Ok((scene, seed))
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
        preset,
        grouping,
        words.ranges.as_deref(),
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
/// karaoke lights, or of its first.
fn still_time(
    caption: &nuzky_engine::model::Clip,
    anim_in: Option<Animation>,
    anim_out: Option<Animation>,
    frame_us: f64,
) -> i64 {
    let words = match &caption.content {
        ClipContent::Text { words, .. } => words.as_slice(),
        _ => &[],
    };
    let said = words.get(1).or(words.first()).map(|w| caption.start_us + (w.start_us + w.end_us) / 2);
    let low = caption.start_us + anim_in.map_or(0, |a| a.duration_us);
    let high = caption.end_us() - anim_out.map_or(0, |a| a.duration_us) - frame_us.ceil() as i64;
    let middle = caption.start_us + caption.duration_us / 2;
    if low > high { middle } else { said.unwrap_or(middle).clamp(low, high) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_plays_export_frames_at_about_fifteen_a_second() {
        let mut project = Project::new("tiles");
        project.canvas.fps = 30;
        let text: EditCmd = serde_json::from_value(serde_json::json!({
            "type": "addText", "startUs": 0, "text": "Hi", "style": {"fontSize": 80, "color": "#ffffff"}
        }))
        .unwrap();
        project.apply(text).unwrap();
        let end = project.duration_us();
        let (times, fps) = motion_times(&project, 0, 1_000_000.min(end));
        assert_eq!((step(&project), fps), (2, 15.0));
        assert!(times.iter().all(|&t| t < end));
        assert_eq!(times[..3], [frame_time_us(0, 30), frame_time_us(2, 30), frame_time_us(4, 30)]);
        project.canvas.fps = 60;
        assert_eq!(step(&project), 4);
        assert_eq!(
            motion_times(&project, 0, 10_000_000).0.len() as i64,
            (end.min(MAX_MOTION_US) * 15 + 999_999) / 1_000_000
        );
    }

    #[test]
    fn a_stretch_longer_than_a_tile_plays_is_spread_over_its_time() {
        let mut project = Project::new("tiles");
        project.canvas.fps = 30;
        let text: EditCmd = serde_json::from_value(serde_json::json!({
            "type": "addText", "startUs": 27_000_000, "text": "Hi", "style": {"fontSize": 80, "color": "#ffffff"}
        }))
        .unwrap();
        project.apply(text).unwrap();
        let (times, fps) = motion_times(&project, 1_000_000, 31_000_000);
        // 60 frames over the 29 s up to the end, played in 4 s: the move from start to end, not its first 4 s.
        assert_eq!((times.len(), fps), (60, 15.0));
        assert_eq!(times[0], frame_time_us(30, 30));
        assert_eq!(*times.last().unwrap(), frame_time_us(899, 30));
        assert!(times.windows(2).all(|w| w[0] < w[1]));
        // At 1 fps 5 s has five frames, each played once.
        project.canvas.fps = 1;
        let (times, fps) = motion_times(&project, 0, 5_000_000);
        assert_eq!((times.len(), fps), (5, 1.25));
    }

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

    #[test]
    fn a_caption_a_frame_long_is_shown_on_its_frame() {
        // At 30 fps only the frame at 100 000 us shows a caption from 90 000 to 123 334 us.
        assert_eq!(frame_in(30, 106_667, 90_000, 123_334), 100_000);
        assert_eq!(frame_in(30, 800_000, 700_000, 1_000_000), 800_000);
        assert_eq!(frame_in(30, 1_005, 1_005, 500_000), frame_time_us(1, 30));
    }

    #[test]
    fn a_tile_is_in_the_canvas_shape_and_never_larger_than_its_limit() {
        let mut project = Project::new("tiles");
        assert_eq!(size(&project, 184), (184, 328));
        project.canvas.width = 1920;
        project.canvas.height = 1080;
        assert_eq!(size(&project, 2000), (480, 270));
        project.canvas.width = 1080;
        project.canvas.height = 1920;
        assert_eq!(size(&project, 2000), (270, 480));
    }
}
