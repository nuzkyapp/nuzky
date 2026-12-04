//! The spike's measurements, the same code on the phone and on a Mac: export, captions, preview and memory.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use nuzky_analysis::{VAD_MODEL, models_dir};
use nuzky_engine::export::{ExportOptions, export};
use nuzky_engine::model::Project;
use nuzky_mcp::transcript;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::{Value, json};

use crate::player::{Msg, Player};
use crate::{LANGUAGE, project_from};

pub struct Plan {
    pub video: PathBuf,
    pub speech: PathBuf,
    pub models: Vec<String>,
    pub repeats: usize,
    pub out: PathBuf,
    pub cache: PathBuf,
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { bail!("CANCELLED") } else { Ok(()) }
}

pub fn peak_memory_mb() -> f64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: getrusage fills the struct it is given.
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    usage.ru_maxrss as f64 / 1_048_576.0
}

fn machine() -> String {
    let mut buf = [0u8; 64];
    let mut len = buf.len();
    // SAFETY: the buffer and its length are valid for the call.
    unsafe { libc::sysctlbyname(c"hw.machine".as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    String::from_utf8_lossy(&buf[..len.saturating_sub(1)]).into_owned()
}

pub fn first_seconds(mut project: Project, seconds: i64) -> Project {
    for track in &mut project.tracks {
        track.clips.retain(|clip| clip.start_us < seconds * 1_000_000);
        for clip in &mut track.clips {
            clip.duration_us = clip.duration_us.min(seconds * 1_000_000 - clip.start_us);
        }
    }
    project
}

pub fn run(plan: &Plan, cancel: &AtomicBool, report: &mut dyn FnMut(f32, &str)) -> Result<Value> {
    let video = Arc::new(project_from(std::slice::from_ref(&plan.video))?);
    let steps = (2 * plan.repeats + 2 * plan.models.len() * plan.repeats + 1) as f32;
    let mut step = 0.0;
    let mut tick = |name: &str, report: &mut dyn FnMut(f32, &str)| {
        report(step / steps, name);
        step += 1.0;
    };

    for asset in video.assets.iter().filter(|asset| nuzky_engine::audio::has_audio(asset)) {
        nuzky_engine::audio::ensure_pcm(&plan.cache, asset, |_| check(cancel))?;
    }
    let mut exports = Vec::new();
    for side in [1080, 2160] {
        for run in 0..plan.repeats {
            check(cancel)?;
            tick(&format!("Export {side}p, run {}", run + 1), report);
            let out = plan.out.with_file_name(format!("bench-{side}-{run}.mp4"));
            std::fs::remove_file(&out).ok();
            let options = ExportOptions { resolution: Some(side), fps: Some(30), ..ExportOptions::default() };
            let started = Instant::now();
            export(&first_seconds((*video).clone(), 30), &plan.cache, &out, &options, cancel, |_| {})?;
            let seconds = started.elapsed().as_secs_f64();
            exports.push(json!({ "side": side, "run": run, "seconds": seconds, "bytes": std::fs::metadata(&out)?.len(), "path": out }));
        }
    }

    let mut captions = Vec::new();
    for model in &plan.models {
        for measured in [false, true] {
            for run in 0..plan.repeats {
                check(cancel)?;
                tick(&format!("Captions {model}{}, run {}", if measured { " with word times" } else { "" }, run + 1), report);
                let mut result = captions_once(&plan.speech, model, measured, &plan.cache, cancel, &mut |_| {})?;
                result["run"] = json!(run);
                captions.push(result);
            }
        }
    }

    check(cancel)?;
    tick("Preview", report);
    let player = Player::start(video.clone(), plan.cache.clone());
    player.send(Msg::View(750, 1334))?;
    std::thread::sleep(Duration::from_secs(2));
    player.stats(true)?;
    let mut preview = Vec::new();
    for run in 0..plan.repeats {
        check(cancel)?;
        player.send(Msg::Seek(video.duration_us() * run as i64 / (plan.repeats as i64 + 1)))?;
        std::thread::sleep(Duration::from_secs(1));
        player.stats(true)?;
        player.send(Msg::Play)?;
        std::thread::sleep(Duration::from_secs(20));
        player.send(Msg::Pause)?;
        std::thread::sleep(Duration::from_millis(500));
        let mut playing = player.stats(true)?;
        let duration = video.duration_us().max(1);
        for seek in 0..10 {
            player.send(Msg::Seek(duration * (seek * 7 % 10 + run as i64) / 11))?;
            std::thread::sleep(Duration::from_millis(800));
        }
        let seeking = player.stats(true)?;
        playing["run"] = json!(run);
        playing["seekMsMedian"] = seeking["seekMsMedian"].clone();
        playing["seekMsP95"] = seeking["seekMsP95"].clone();
        playing["seeks"] = seeking["seeks"].clone();
        preview.push(playing);
    }
    drop(player);
    report(1.0, "Done");

    let source = &video.assets[0];
    let result = json!({
        "machine": machine(),
        "video": { "width": source.width, "height": source.height, "fps": source.fps, "seconds": source.duration_us as f64 / 1e6 },
        "exports": exports, "captions": captions, "preview": preview, "peakMemoryMb": peak_memory_mb(),
    });
    std::fs::write(&plan.out, serde_json::to_vec_pretty(&result)?)?;
    Ok(result)
}

/// Recognises the Czech speech of `speech` once, with the word timing model when `measured`, as the captions do.
pub fn captions_once(
    speech: &Path,
    model: &str,
    measured: bool,
    cache: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(f32),
) -> Result<Value> {
    let project = project_from(&[speech.to_path_buf()])?;
    let asset = project.assets.first().context("No speech file")?;
    let store = TranscriptStore::open()?;
    let models = (models_dir().join(format!("ggml-{model}.bin")), models_dir().join(VAD_MODEL));
    let started = Instant::now();
    let mut aligning = None;
    let stage = |stage| match stage {
        transcript::Stage::Recognising(part) => report(part * 0.5),
        transcript::Stage::Aligning(part) => {
            aligning.get_or_insert_with(Instant::now);
            report(0.5 + part * 0.5)
        }
        _ => {}
    };
    let record = if measured {
        transcript::recognise(&store, asset, cache, model, &models, LANGUAGE, cancel, stage)?
    } else {
        transcript::recognise_estimated(&store, asset, cache, model, &models, LANGUAGE, cancel, stage)?
    };
    let total = started.elapsed();
    let whisper = aligning.map_or(total, |at| at - started);
    let text: String = record.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    Ok(json!({
        "model": model, "measured": measured, "seconds": total.as_secs_f64(),
        "whisperSeconds": whisper.as_secs_f64(), "alignSeconds": (total - whisper).as_secs_f64(),
        "aligned": record.alignment.is_some(), "words": record.words.len(),
        "text": text.chars().take(300).collect::<String>(), "peakMemoryMb": peak_memory_mb(),
    }))
}

pub fn plan_from(args: &Value, cache: &Path) -> Result<Plan> {
    let text = |name: &str| args[name].as_str().map(PathBuf::from).with_context(|| format!("{name} is missing"));
    Ok(Plan {
        video: text("video")?,
        speech: text("speech")?,
        models: serde_json::from_value(args["models"].clone())
            .unwrap_or_else(|_| vec!["base".into(), "small".into(), "large-v3-turbo-q5_0".into()]),
        repeats: args["repeats"].as_u64().unwrap_or(3) as usize,
        out: text("out")?,
        cache: cache.to_path_buf(),
    })
}
