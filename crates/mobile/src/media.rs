//! What the editor adds to a project: files probed before they join it, the sound library with its preview, and the
//! waveform the timeline draws on a sound.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use nuzky_engine::audio::waveform_peaks;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind, Project, Stem};
use nuzky_mcp::sounds::{self, Kind};
use nuzky_preview::AudioOut;
use nuzky_session::Expect;
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::jobs;

/// The sound preview playing now, by its job id.
static PREVIEW: Mutex<Option<String>> = Mutex::new(None);

/// A photo is decoded whole while it is read, and phones have little memory.
const FILES_READ_AT_ONCE: usize = 2;

/// Probes the files the user picked, without adding them, which is an edit of the editor's. `silent` names the videos whose sound Nuzky cannot play, with why.
pub fn probe(paths: Vec<String>) -> Value {
    let (mut assets, mut failed, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    let read = nuzky_core::jobs::several(paths, FILES_READ_AT_ONCE, |path| {
        let probed = nuzky_session::local_media_path(&path)
            .and_then(|()| nuzky_engine::media::probe(Path::new(&path), new_id()));
        (path, probed)
    });
    for (path, probed) in read {
        match probed {
            Ok(asset) => {
                if asset.kind == AssetKind::Video
                    && !asset.has_audio
                    && let Ok(Some(why)) = nuzky_engine::media::unplayable_sound(Path::new(&path))
                {
                    silent.push(json!({ "path": path, "error": why }));
                }
                assets.push(asset);
            }
            Err(error) => failed.push(json!({ "path": path, "error": format!("{error:#}") })),
        }
    }
    json!({ "assets": assets, "failed": failed, "silent": silent })
}

/// One page of Openverse results for `query`, which is all that leaves the phone.
pub fn search(query: String, kind: Kind, page: u32) -> Result<Value> {
    jobs::spawn("soundSearch", move |_, _| Ok(json!(sounds::search(&query, kind, None, page)?)))
}

/// Copies sound files the user picked into the library as `kind`; the job ends with the sounds and what was not added.
pub fn import_sounds(paths: Vec<PathBuf>, kind: Kind) -> Result<Value> {
    jobs::spawn("soundImport", move |cancel, _| Ok(json!(sounds::import(&paths, kind, cancel)?)))
}

/// What a preview plays: a sound of the library by its id, a file of the project, or a voice saying its sample.
pub enum Source {
    Library(String),
    File(String),
    Voice(String),
}

/// Plays a sound apart from the project, downloading only that sound first when it is not on the phone. A new
/// preview or `stop_preview` stops it; the job ends with the sound.
pub fn preview(source: Source, cache: PathBuf) -> Result<Value> {
    stop_preview();
    let job = jobs::spawn("soundPreview", move |cancel, report| {
        let path = match source {
            Source::Library(id) => {
                sounds::fetch(&id, &cache, || cancel.load(Ordering::Relaxed), |p| report(p, "Downloading"))?.0
            }
            Source::File(path) => {
                nuzky_session::local_media_path(&path)?;
                PathBuf::from(path)
            }
            Source::Voice(id) => nuzky_mcp::read_aloud::sample(&nuzky_mcp::read_aloud::voice(&id)?, &cache, cancel)?,
        };
        let (project, duration_us) = nuzky_core::sounds::preview_project(&path, &cache, cancel)?;
        let duration_us = duration_us.max(1);
        let project = Arc::new(Mutex::new(Arc::new(project)));
        let play = |at| AudioOut::start(project.clone(), at, 1.0, cache.clone(), Arc::default());
        let mut out = play(0);
        while !cancel.load(Ordering::Relaxed) && out.now_us() < duration_us + 150_000 {
            report((out.now_us() as f32 / duration_us as f32).min(1.0), "Playing");
            if out.lost() {
                out = play(out.now_us());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(Value::Null)
    })?;
    *PREVIEW.lock().unwrap() = job.as_str().map(str::to_owned);
    Ok(job)
}

pub fn stop_preview() {
    if let Some(old) = PREVIEW.lock().unwrap().take() {
        jobs::cancel(&old).ok();
    }
}

/// Where a sound of the library goes: at a time on a sound track, or into a clip in place of its own.
pub enum Target {
    At(i64),
    Clip(String),
}

/// Puts the sound in the project as one undo step, downloading it first when needed; one the project has already is
/// used again. The job ends with the project after it.
pub fn add_sound(host: Arc<Host>, epoch: Option<String>, id: String, target: Target, cache: PathBuf) -> Result<Value> {
    let there = host.session.state()?.same_timeline();
    jobs::spawn("soundAdd", move |cancel, report| {
        let existing = nuzky_core::sounds::existing(&host.session.state()?.project, &id);
        let downloaded = match existing {
            Some(_) => None,
            None => Some(sounds::asset(&id, &cache, || cancel.load(Ordering::Relaxed), |p| report(p, "Downloading"))?),
        };
        jobs::check(cancel)?;
        let cmds = match target {
            Target::At(start_us) => nuzky_core::sounds::add_edits(existing, downloaded, start_us),
            Target::Clip(clip_id) => nuzky_core::sounds::replace_edits(existing, downloaded, clip_id),
        };
        place(&host, epoch.as_deref(), cmds, there)
    })
}

/// Applies what a job made as one undo step, on the timeline `there` names, and answers the project after it, unless the project the job was for was
/// closed or is another one by now.
pub fn place(host: &Arc<Host>, epoch: Option<&str>, cmds: Vec<EditCmd>, there: Expect) -> Result<Value> {
    let current = host.session.stamp().session_epoch;
    ensure!(crate::is_open(host) && epoch.is_none_or(|e| e == current), "EPOCH_CHANGED: another project is open now");
    let result = host.session.edit(cmds, None, there)?;
    Ok(serde_json::to_value(host.session.snapshot(result.outcome.select, None)?)?)
}

/// A picture of the first frame of a video or picture the editor offers to add, kept by its asset id and its file,
/// as a relinked asset has another file.
pub fn thumb(asset: Asset, cache: &Path) -> Result<Value> {
    let mut file = DefaultHasher::new();
    asset.path.hash(&mut file);
    let path = cache.join("frames").join(format!("asset-{}-{:x}.png", asset.id, file.finish()));
    if path.exists() {
        return Ok(json!(path));
    }
    ensure!(asset.kind != AssetKind::Audio && asset.width > 0 && asset.height > 0, "This file has no picture");
    nuzky_session::local_media_path(&asset.path)?;
    let k = 240.0 / asset.width.max(asset.height) as f32;
    let (width, height) =
        (((asset.width as f32 * k) as u32).max(2) & !1, ((asset.height as f32 * k) as u32).max(2) & !1);
    let mut project = Project::new("Thumbnail");
    project.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None })?;
    let asset_id = asset.id.clone();
    project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
    project.apply(EditCmd::AddClip { asset_id, start_us: Some(0), track_id: None })?;
    let frame = crate::work::frame(project, 0, (width, height), cache)?;
    std::fs::rename(frame.as_str().context("frame")?, &path)?;
    Ok(json!(path))
}

/// The waveform of an asset's sound, or of its voice or background alone, 50 peaks a second from 0 to 255, and whether
/// all of it is there yet.
pub fn peaks(project: &Project, asset_id: &str, stem: Option<Stem>, cache: &Path) -> Result<Value> {
    let asset = project.asset(asset_id).context("Unknown media")?;
    let (peaks, complete) = waveform_peaks(cache, asset, stem.unwrap_or_default(), 0, usize::MAX)?;
    Ok(json!({ "peaks": peaks, "complete": complete, "perSecond": nuzky_engine::audio::PEAKS_PER_SECOND }))
}
