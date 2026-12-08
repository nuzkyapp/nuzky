//! What the editor adds to a project: files probed before they join it, the sound library with its preview, and
//! what the timeline draws on a sound: its waveform and its beat.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use nuzky_engine::audio::{ensure_pcm, waveform_peaks};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project};
use nuzky_mcp::sounds::{self, Kind};
use nuzky_preview::AudioOut;
use nuzky_session::Expect;
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::jobs;

/// The sound preview playing now, by its job id.
static PREVIEW: Mutex<Option<String>> = Mutex::new(None);

/// Probes the files the user picked, without adding them: the editor adds each with the edit that places it, so
/// adding is one undo step.
pub fn probe(paths: Vec<String>) -> Value {
    let (mut assets, mut failed) = (Vec::new(), Vec::new());
    for path in paths {
        let probed = nuzky_session::local_media_path(&path)
            .and_then(|()| nuzky_engine::media::probe(Path::new(&path), new_id()));
        match probed {
            Ok(asset) => assets.push(asset),
            Err(error) => failed.push(json!({ "path": path, "error": format!("{error:#}") })),
        }
    }
    json!({ "assets": assets, "failed": failed })
}

pub fn built_in() -> Value {
    json!(sounds::built_in(""))
}

/// One page of Openverse results for `query`, which is all that leaves the phone.
pub fn search(query: String, kind: Kind, page: u32) -> Result<Value> {
    jobs::spawn("soundSearch", move |_, _| Ok(json!(sounds::search(&query, kind, None, page)?)))
}

/// What a preview plays: a sound of the library by its id, or a file of the project.
pub enum Source {
    Library(String),
    File(String),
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
        };
        let asset = nuzky_engine::media::probe(&path, "sound-preview".into())?;
        ensure!(asset.kind == AssetKind::Audio, "SOUND_UNAVAILABLE: this file is not a sound");
        ensure_pcm(&cache, &asset, |_| jobs::check(cancel))?;
        let mut project = Project::new("Preview");
        let duration_us = asset.duration_us.max(1);
        project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
        project.apply(EditCmd::AddClip { asset_id: "sound-preview".into(), start_us: Some(0), track_id: None })?;
        let out =
            AudioOut::start(Arc::new(Mutex::new(Arc::new(project))), 0, 1.0, cache, Arc::new(AtomicBool::new(false)));
        while !cancel.load(Ordering::Relaxed) && out.now_us() < duration_us + 150_000 {
            report((out.now_us() as f32 / duration_us as f32).min(1.0), "Playing");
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

/// Adds the sound at `start_us` on a sound track as one undo step, downloading it first when needed; a sound the
/// project has already gets another clip. The job ends with the project after it.
pub fn add_sound(host: Arc<Host>, epoch: Option<String>, id: String, start_us: i64, cache: PathBuf) -> Result<Value> {
    jobs::spawn("soundAdd", move |cancel, report| {
        let project = host.session.state()?.project;
        let existing = sounds::existing(&project.assets, &id).map(|a| a.id.clone());
        let mut cmds = Vec::new();
        let asset_id = match existing {
            Some(asset_id) => asset_id,
            None => {
                let asset =
                    sounds::asset(&id, &cache, || cancel.load(Ordering::Relaxed), |p| report(p, "Downloading"))?;
                let asset_id = asset.id.clone();
                cmds.push(EditCmd::AddAssets { assets: vec![asset] });
                asset_id
            }
        };
        cmds.push(EditCmd::AddClip { asset_id, start_us: Some(start_us.max(0)), track_id: None });
        let current = host.session.stamp().session_epoch;
        ensure!(
            crate::is_open(&host) && epoch.is_none_or(|e| e == current),
            "EPOCH_CHANGED: another project is open now"
        );
        let result = host.session.edit(cmds, None, Expect::default())?;
        Ok(serde_json::to_value(host.session.snapshot(result.outcome.select, None)?)?)
    })
}

/// A picture of the first frame of a video or picture the editor offers to add, kept by its asset id.
pub fn thumb(asset: Asset, cache: &Path) -> Result<Value> {
    let path = cache.join("frames").join(format!("asset-{}.png", asset.id));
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

/// The waveform of an asset's sound, 50 peaks a second from 0 to 255, and whether all of it is there yet.
pub fn peaks(project: &Project, asset_id: &str, cache: &Path) -> Result<Value> {
    let asset = project.asset(asset_id).context("Unknown media")?;
    let (peaks, complete) = waveform_peaks(cache, asset, 0, usize::MAX)?;
    Ok(json!({ "peaks": peaks, "complete": complete, "perSecond": nuzky_engine::audio::PEAKS_PER_SECOND }))
}

/// Finds the beat of the sound under `clip_id` as a job: the start of each bar, in the file's own time.
pub fn beats(project: &Project, clip_id: &str, cache: PathBuf) -> Result<Value> {
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id).context("Unknown clip")?;
    let ClipContent::Media { asset_id, .. } = &clip.content else { anyhow::bail!("This clip has no sound") };
    let asset = project.asset(asset_id).context("Unknown media")?.clone();
    ensure!(asset.has_audio, "This clip has no sound");
    jobs::spawn("beats", move |cancel, report| {
        ensure_pcm(&cache, &asset, |p| {
            report(p * 0.95, "Finding the beat");
            jobs::check(cancel)
        })?;
        let beats = nuzky_analysis::beats_cancellable(&asset, &cache, || cancel.load(Ordering::Relaxed))?;
        ensure!(beats.confidence >= nuzky_mcp::beats::MIN_CONFIDENCE, "This sound has no steady beat.");
        let bars: Vec<i64> = beats
            .beats_us
            .iter()
            .skip(beats.first_downbeat)
            .step_by(4)
            .copied()
            .filter(|&us| us >= beats.steady_from_us)
            .collect();
        Ok(json!({ "path": asset.path, "barsUs": bars }))
    })
}
