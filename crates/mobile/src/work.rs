//! Projects on the phone and the slow work on them: the list, new projects, models, export, captions, thumbnails.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{CaptionGrouping, VAD_MODEL, align_model, models_dir};
use nuzky_engine::edit::{CaptionPreset, EditCmd, caption_preset, new_id};
use nuzky_engine::export::{
    ExportOptions, Quality, VideoEncoderFailed, export as render_export, export_size, hardware_bits_per_pixel,
    hardware_hevc, hardware_hevc_failed,
};
use nuzky_engine::model::{Asset, Project, ThumbnailFormat};
use nuzky_engine::recap::{Recap, RecapOptions};
use nuzky_engine::render::{Pending, Renderer, Wait};
use nuzky_engine::thumbnail::{self, ImageKind};
use nuzky_mcp::model_download::{self, Integrity, huggingface};
use nuzky_mcp::{sample, transcript};
use nuzky_session::host::Host;
use nuzky_session::store;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::{Value, json};

use crate::jobs::{self, Report};
use crate::vision;

/// A renderer for pictures the editor shows. A clip whose person is not found yet shows as recorded, as in the
/// preview.
pub fn renderer(cache: &Path) -> Result<Renderer> {
    let mut renderer = Renderer::new()?;
    renderer.use_mattes(cache.to_path_buf(), Pending::Original);
    Ok(renderer)
}

/// The language whose word timing model the phone offers; recognition itself detects the language.
const TIMING_LANGUAGE: &str = "cs";
const SAMPLE: &[u8] = include_bytes!("../../../assets/sample/spotlight-effect.mp4");
const SAMPLE_FILE: &str = "The spotlight effect.mp4";

/// Points a project at Nuzky's folder where iOS keeps it now. iOS moves an app's folder when the app is updated or
/// installed again, so the media Nuzky keeps there, which projects name by full path, would look deleted.
pub fn relocate(project: &Path) -> Result<()> {
    let data = store::data_dir();
    let here = format!("{}/", data.display());
    let marker = format!(
        "/{}/{}/",
        data.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    );
    let Ok(loaded) = store::load(project) else { return Ok(()) };
    let Some(before) = loaded.assets.iter().find_map(|asset| {
        let at = asset.path.find(&marker)?;
        let prefix = &asset.path[..at + marker.len()];
        (prefix != here && !Path::new(&asset.path).exists()).then(|| prefix.to_owned())
    }) else {
        return Ok(());
    };
    log::info!("moving {} from {before} to {here}", project.display());
    let _lock = nuzky_session::lock_project(project, true)?;
    // The kept versions stay as they are: each is stored under the hash of its text, so a changed one would be dropped.
    for file in [project.to_path_buf(), store::sidecar(project, ".checkpoint.json")] {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let modified = std::fs::metadata(&file)?.modified()?;
        let temp = store::sidecar(&file, ".relocating");
        std::fs::write(&temp, text.replace(&before, &here))?;
        std::fs::File::options().write(true).open(&temp)?.set_modified(modified)?;
        std::fs::rename(&temp, &file)?;
    }
    Ok(())
}

/// Every project, newest first, with its shape and a picture of its first frame once one is made.
pub fn projects(cache: &Path) -> Result<Value> {
    let posters = cache.join("posters");
    let mut missing = Vec::new();
    let list: Vec<Value> = store::list()
        .into_iter()
        .filter_map(|summary| {
            if let Err(error) = relocate(Path::new(&summary.path)) {
                log::warn!("moving {}: {error:#}", summary.path);
            }
            let project = store::load(Path::new(&summary.path)).ok()?;
            let poster = posters.join(format!("{}-{}.png", poster_key(&summary.path), summary.modified_ms));
            if !poster.exists() && project.duration_us() > 0 {
                missing.push((project.clone(), poster.clone()));
            }
            let mut value = serde_json::to_value(&summary).ok()?;
            value["width"] = json!(project.canvas.width);
            value["height"] = json!(project.canvas.height);
            value["poster"] = if poster.exists() { json!(poster) } else { Value::Null };
            value["missing"] = json!(project.assets.iter().any(|asset| !Path::new(&asset.path).exists()));
            Some(value)
        })
        .collect();
    if !missing.is_empty() {
        let cache = cache.to_path_buf();
        jobs::spawn("posters", move |cancel, _| {
            std::fs::create_dir_all(missing[0].1.parent().context("poster folder")?)?;
            let mut renderer = renderer(&cache)?;
            for (project, path) in missing {
                jobs::check(cancel)?;
                let (w, h) = fit(&project, 480);
                let rgba = renderer.render(&project, 0, w, h, Wait::Exact, false)?;
                write_png(&path, w, h, &rgba)?;
            }
            Ok(Value::Null)
        })?;
    }
    Ok(json!(list))
}

fn poster_key(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The size of a picture of `project` whose longer side is `side`, both even.
fn fit(project: &Project, side: u32) -> (u32, u32) {
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    let k = side as f32 / w.max(h);
    (((w * k) as u32).max(2) & !1, ((h * k) as u32).max(2) & !1)
}

pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Makes a project of `media` in Nuzky's projects folder, in `format` (`9:16`, `16:9`, `1:1` or `original`).
pub fn create(media: &[PathBuf], format: &str) -> Result<PathBuf> {
    let assets = media.iter().map(|path| nuzky_engine::media::probe(path, new_id())).collect::<Result<Vec<Asset>>>()?;
    let name = media
        .first()
        .and_then(|m| m.file_stem())
        .map_or_else(|| "Untitled".into(), |s| s.to_string_lossy().into_owned());
    let mut project = store::project_from_media(&name, assets)?;
    let canvas = match format {
        "9:16" | "original" if media.is_empty() => Some((1080, 1920)),
        "9:16" => Some((1080, 1920)),
        "16:9" => Some((1920, 1080)),
        "1:1" => Some((1080, 1080)),
        _ => None,
    };
    if let Some((width, height)) = canvas.filter(|&(w, h)| (w, h) != (project.canvas.width, project.canvas.height)) {
        project.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None })?;
    }
    let path = store::new_project_path();
    store::create(&path, &project)?;
    Ok(path)
}

/// A new project of the sample video, whose words are known, so captions work before any model is on the phone.
pub fn sample_project() -> Result<PathBuf> {
    let data = store::data_dir();
    let video = data.join("samples").join(SAMPLE_FILE);
    if std::fs::read(&video).map_or(true, |bytes| bytes != SAMPLE) {
        std::fs::create_dir_all(video.parent().context("sample folder")?)?;
        nuzky_mcp::sounds::publish(&video, |file| Ok(std::io::Write::write_all(file, SAMPLE)?))?;
    }
    let mut asset = nuzky_engine::media::probe(&video, new_id())?;
    asset.credit = Some(sample::manifest().credit.clone());
    let transcripts = TranscriptStore::open()?;
    if transcripts.get(&asset)?.is_none() {
        transcripts.put(&asset, &sample::transcript())?;
    }
    let project = store::project_from_media("Sample video", vec![asset])?;
    let path = store::new_project_path();
    store::create(&path, &project)?;
    Ok(path)
}

fn installed(path: &Path, size: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|file| file.len() == size)
}

pub fn speech_models() -> Value {
    let aligner = align_model(TIMING_LANGUAGE).expect("Czech has a word timing model");
    let dir = models_dir();
    json!({
        "models": transcript::MODELS.iter().map(|(id, label, integrity)| json!({
            "id": id, "label": label, "bytes": integrity.size,
            "installed": installed(&transcript::model_path(id), integrity.size),
        })).collect::<Vec<_>>(),
        "voiceDetector": {
            "bytes": transcript::VAD_INTEGRITY.size,
            "installed": installed(&dir.join(VAD_MODEL), transcript::VAD_INTEGRITY.size),
        },
        "wordTiming": { "bytes": aligner.size, "installed": installed(&dir.join(aligner.file), aligner.size) },
    })
}

/// Downloads the speech models `ids`, the voice detector and, with `word_timing`, the word timing model, each checked
/// against its pinned SHA-256 and continuing a download that stopped.
pub fn download_models(ids: Vec<String>, word_timing: bool) -> Result<Value> {
    let dir = models_dir();
    let mut files = vec![(
        huggingface(&format!("https://huggingface.co/ggml-org/whisper-vad/resolve/main/{VAD_MODEL}")),
        dir.join(VAD_MODEL),
        transcript::VAD_INTEGRITY,
    )];
    if word_timing {
        let aligner = align_model(TIMING_LANGUAGE).expect("Czech has a word timing model");
        files.push((
            huggingface(aligner.url),
            dir.join(aligner.file),
            Integrity { size: aligner.size, sha256: aligner.sha256 },
        ));
    }
    for id in &ids {
        let (_, _, integrity) =
            transcript::MODELS.iter().find(|(model, ..)| model == id).context("Unknown speech model")?;
        let url = huggingface(&format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{id}.bin"));
        files.push((url, transcript::model_path(id), *integrity));
    }
    files.retain(|(_, path, integrity)| !installed(path, integrity.size));
    jobs::spawn("models", move |cancel, report| {
        let total: u64 = files.iter().map(|(_, _, integrity)| integrity.size).sum::<u64>().max(1);
        let mut done = 0;
        for (url, path, integrity) in &files {
            let share = integrity.size as f32 / total as f32;
            let before = done as f32 / total as f32;
            model_download::download(url, path, *integrity, cancel, |part| {
                report(before + part * share, "Downloading")
            })
            .map_err(|error| transcript::download_failed(error, "captions model"))?;
            done += integrity.size;
        }
        Ok(speech_models())
    })
}

pub fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => folder_size(&entry.path()),
            _ => entry.metadata().map_or(0, |m| m.len()),
        })
        .sum()
}

/// Removes what Nuzky can make again from the videos; the log it is writing stays.
pub fn clear_cache(cache: &Path) -> Result<()> {
    for entry in std::fs::read_dir(cache)?.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(nuzky_core::diagnostics::is_log) {
            continue;
        }
        if path.is_dir() { std::fs::remove_dir_all(&path)? } else { std::fs::remove_file(&path)? }
    }
    Ok(())
}

#[cfg(unix)]
fn free_bytes(dir: &Path) -> Option<u64> {
    let path = std::ffi::CString::new(dir.as_os_str().to_string_lossy().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated and `stats` points to writable storage of the required size.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs initialized `stats` on success.
    let stats = unsafe { stats.assume_init() };
    #[allow(clippy::unnecessary_cast, reason = "statvfs field widths differ between Unix targets")]
    Some(stats.f_bavail as u64 * stats.f_frsize as u64)
}

/// The phone engine runs only on phones; elsewhere it is only compiled with the workspace.
#[cfg(not(unix))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

fn export_options(
    project: &Project,
    resolution: Option<u32>,
    fps: Option<u32>,
    quality: Quality,
) -> Result<ExportOptions> {
    let mut options = ExportOptions { resolution, fps, crf: quality.crf(), ..ExportOptions::default() };
    let (w, h) = export_size(project, &options)?;
    options.hevc = hardware_hevc((w, h, fps.unwrap_or(project.canvas.fps)));
    Ok(options)
}

/// About how big an export gets: the video at the encoder's bit rate and the sound at 192 kb/s.
fn export_bytes(project: &Project, options: &ExportOptions) -> Result<u64> {
    let (w, h) = export_size(project, options)?;
    let fps = options.fps.unwrap_or(project.canvas.fps);
    let video = f64::from(w) * f64::from(h) * f64::from(fps) * hardware_bits_per_pixel(options.crf, options.hevc) / 8.0;
    Ok(((video + 24_000.0) * project.duration_us() as f64 / 1e6) as u64)
}

fn codec(options: &ExportOptions) -> &'static str {
    if options.hevc { "HEVC" } else { "H.264" }
}

/// The codec an export of the open project at `resolution` and `fps` writes, and about how big it gets at each quality.
pub fn export_estimate(host: &Host, resolution: Option<u32>, fps: Option<u32>) -> Result<Value> {
    let project = host.session.state()?.project;
    let options = export_options(&project, resolution, fps, Quality::Recommended)?;
    let bytes = |quality: Quality| export_bytes(&project, &ExportOptions { crf: quality.crf(), ..options.clone() });
    Ok(json!({
        "codec": codec(&options),
        "bytes": {
            "small": bytes(Quality::Small)?,
            "recommended": bytes(Quality::Recommended)?,
            "high": bytes(Quality::High)?,
        },
    }))
}

/// Exports the open project; once it is out, the style learns from it as the desktop's export teaches it.
pub fn export(
    host: &Host,
    cache: PathBuf,
    out: PathBuf,
    resolution: Option<u32>,
    fps: Option<u32>,
    quality: Quality,
) -> Result<Value> {
    let state = host.session.state()?;
    let project = state.project;
    let options = export_options(&project, resolution, fps, quality)?;
    let bytes = export_bytes(&project, &options)?;
    let need = bytes + bytes / 5;
    if let Some(free) = out.parent().and_then(free_bytes)
        && free < need
    {
        bail!("NO_SPACE: {need} {free}");
    }
    let moment = nuzky_mcp::style::moment(&host.session, project.clone(), state.open_run.is_some(), false);
    let transcripts = host.transcripts.clone();
    let size = export_size(&project, &options)?;
    let size = (size.0, size.1, fps.unwrap_or(project.canvas.fps));
    jobs::spawn("export", move |cancel, report| {
        vision::mattes(&project, &cache, cancel, report)?;
        let mut options = options;
        let rendered = render_export(&project, &cache, &out, &options, cancel, |p| report(p.fraction, p.phase.label()));
        if let Err(error) = &rendered
            && options.hevc
            && error.downcast_ref::<VideoEncoderFailed>().is_some()
        {
            log::warn!("HEVC export failed partway, writing H.264 instead: {error:#}");
            hardware_hevc_failed(size);
            options.hevc = false;
            render_export(&project, &cache, &out, &options, cancel, |p| report(p.fraction, p.phase.label()))?;
        } else {
            rendered?;
        }
        learn(moment, transcripts);
        Ok(json!({ "path": out, "bytes": std::fs::metadata(&out)?.len(), "codec": codec(&options) }))
    })
}

/// Keeps what an exported cut teaches on its own thread, so the export ends at once; a failure only loses a lesson.
fn learn(moment: Result<Option<nuzky_mcp::style::Moment>>, transcripts: TranscriptStore) {
    let learned = move || -> Result<()> {
        let Some(moment) = moment? else { return Ok(()) };
        if let Some(evidence) = moment.lesson(&transcripts)? {
            nuzky_mcp::style::Store::default().keep_evidence(evidence)?;
        }
        Ok(())
    };
    let spawned = std::thread::Builder::new().name("style-learn".into()).spawn(move || {
        if let Err(error) = learned() {
            log::warn!("learning the style: {error:#}");
        }
    });
    if let Err(error) = spawned {
        log::warn!("learning the style: {error}");
    }
}

/// Fails at once when a clip with sound has no words yet and `model` is not on the phone.
fn check_speech_models(host: &Host, model: &str) -> Result<()> {
    let view = host.session.state()?;
    let heard = transcript::heard_assets(&view.project);
    let unheard = view
        .project
        .assets
        .iter()
        .filter(|a| heard.contains(&a.id))
        .any(|a| host.transcripts.get(a).ok().flatten().is_none());
    if unheard && (!transcript::model_path(model).is_file() || !models_dir().join(VAD_MODEL).is_file()) {
        bail!("MODEL_MISSING: Download the captions model first.");
    }
    Ok(())
}

/// Recognises the speech of every clip with sound that has no words yet; answers the language heard first.
fn hear(
    host: &Host,
    model: &str,
    language: &str,
    measure_words: bool,
    cancel: &AtomicBool,
    report: Report,
) -> Result<Option<String>> {
    let models = (transcript::model_path(model), models_dir().join(VAD_MODEL));
    let view = host.session.state()?;
    let heard = transcript::heard_assets(&view.project);
    let assets: Vec<&Asset> = view.project.assets.iter().filter(|a| heard.contains(&a.id)).collect();
    ensure!(!assets.is_empty(), "No clip has sound.");
    let mut detected = None;
    for (index, asset) in assets.iter().enumerate() {
        let share = 1.0 / assets.len() as f32;
        let at = index as f32 * share;
        if let Some(record) = host.transcripts.get(asset)? {
            detected.get_or_insert(record.language);
            continue;
        }
        let record = recognise(host, asset, model, &models, language, measure_words, cancel, &mut |part, phase| {
            report(at + part * share, phase)
        })?;
        detected.get_or_insert(record.language);
    }
    Ok(detected)
}

/// Recognises the speech of every clip with sound that has no words yet, without changing the project.
pub fn transcribe(host: Arc<Host>, model: String, language: String, measure_words: bool) -> Result<Value> {
    check_speech_models(&host, &model)?;
    jobs::spawn("transcribe", move |cancel, report| {
        let language = hear(&host, &model, &language, measure_words, cancel, report)?;
        Ok(json!({ "language": language }))
    })
}

/// The project's cover in `format` as a JPEG at its full size, drawn as the desktop exports it.
pub fn export_cover(project: Project, format: ThumbnailFormat, out: PathBuf, cache: PathBuf) -> Result<Value> {
    let thumbnail = project.thumbnail(format).cloned().context("Make the cover first.")?;
    jobs::spawn("cover-export", move |cancel, report| {
        if thumbnail.image.is_none() {
            vision::mattes(&project, &cache, cancel, report)?;
        }
        report(0.0, "Rendering");
        let mut renderer = Renderer::new()?;
        renderer.use_mattes(cache.clone(), Pending::Fail);
        let frame = renderer.thumbnail_frame_until(&project, &thumbnail, cancel)?;
        let mask = if thumbnail.needs_mask() { Some(vision::mask(&frame, &cache, cancel, report)?) } else { None };
        jobs::check(cancel)?;
        let rendered = renderer.render_thumbnail(&project, &thumbnail, &frame, mask.as_deref(), format.size().0)?;
        let bytes = thumbnail::encode(&rendered, ImageKind::Jpeg)?;
        thumbnail::save(&out, &bytes, false, cancel)?;
        Ok(json!({ "path": out, "bytes": bytes.len(), "width": rendered.width, "height": rendered.height }))
    })
}

fn recap(host: &Host) -> Result<Recap> {
    let project = host.session.state()?.project;
    let before = nuzky_mcp::recap::raw_import(&project, &host.session.kept_main_assets()?)?;
    Ok(nuzky_mcp::recap::recap(before, project, &host.transcripts)?.0)
}

/// What the export's done screen offers besides the video: the project's cover, the one in the project's
/// shape first, and whether a recap of the cut can be made, which needs a cut and no person outlines.
pub fn export_extras(host: &Host) -> Result<Value> {
    let project = host.session.state()?.project;
    let tall = project.canvas.height >= project.canvas.width;
    let mut covers: Vec<_> = project.thumbnails.iter().map(|t| t.format).collect();
    covers.sort_by_key(|f| (*f == ThumbnailFormat::Cover9x16) != tall);
    let recap =
        recap(host).ok().filter(|r| !r.cuts.is_empty() && nuzky_engine::matte::prepared(&host.cache_dir, &r.after));
    Ok(json!({ "cover": covers.first(), "recap": recap.is_some() }))
}

/// The recap of the cut with its end card, as the desktop's Recap export makes it.
pub fn export_recap(host: Arc<Host>, cache: PathBuf, out: PathBuf) -> Result<Value> {
    let mut recap = recap(&host)?;
    ensure!(!recap.cuts.is_empty(), "Cut something first: a recap shows what the edit removed.");
    jobs::spawn("recap", move |cancel, report| {
        let sound = |id: &str| nuzky_mcp::sounds::asset(id, &cache, || cancel.load(Ordering::Relaxed), |_| {});
        recap.swish = Some(sound("nuzky:swish-tiny")?);
        recap.whoosh = Some(sound("nuzky:swish-short")?);
        recap.land = Some(sound("nuzky:soft-hit")?);
        let options = RecapOptions { end_card: true, replace_existing: false };
        nuzky_engine::recap::render(&recap, &cache, &out, &options, cancel, |p| report(p, "Rendering recap"))?;
        let duration_us = nuzky_engine::recap::duration_us(&recap, true);
        Ok(json!({ "path": out, "bytes": std::fs::metadata(&out)?.len(), "durationUs": duration_us }))
    })
}

/// Recognises the speech of every clip with sound that has no words yet, then makes captions over them in `look`, or
/// else in `preset`, as one undo step: up to `max_words` words and 15 characters each like the computer's Generate,
/// whole phrases with 0.
pub fn captions(
    host: Arc<Host>,
    model: String,
    language: String,
    measure_words: bool,
    preset: String,
    look: Option<CaptionPreset>,
    max_words: usize,
) -> Result<Value> {
    check_speech_models(&host, &model)?;
    let look = match look {
        Some(look) => look,
        None => caption_preset(&preset).context("Unknown caption style")?.clone(),
    };
    jobs::spawn("captions", move |cancel, report| {
        let detected =
            hear(&host, &model, &language, measure_words, cancel, &mut |part, phase| report(part * 0.95, phase))?;
        let view = host.session.state()?;
        let derived = transcript::derive(&view.project, &host.transcripts)?;
        ensure!(!derived.words.is_empty(), "No speech was recognised.");
        report(0.97, "Grouping captions");
        let (cmd, count) =
            transcript::prepare_captions(&view, &derived, look, caption_grouping(max_words), None, &host.cache_dir)?;
        transcript::apply_captions(&host.session, cmd, view.speech_layout_key)?;
        Ok(json!({ "captions": count, "words": derived.words.len(), "language": detected }))
    })
}

fn caption_grouping(max_words: usize) -> CaptionGrouping {
    match max_words {
        0 => CaptionGrouping { max_words: 12, max_chars: 42, ..CaptionGrouping::default() },
        max_words => CaptionGrouping { max_words, max_chars: 15, ..CaptionGrouping::default() },
    }
}

#[allow(clippy::too_many_arguments)]
fn recognise(
    host: &Host,
    asset: &Asset,
    model: &str,
    models: &(PathBuf, PathBuf),
    language: &str,
    measure_words: bool,
    cancel: &AtomicBool,
    report: Report,
) -> Result<nuzky_session::transcripts::Record> {
    let mut stage = |stage| match stage {
        transcript::Stage::Recognising(part) => {
            report(if measure_words { part * 0.6 } else { part }, "Recognising speech")
        }
        transcript::Stage::Aligning(part) => report(0.6 + part * 0.4, "Measuring word times"),
        transcript::Stage::DownloadingAligner(part) => report(0.6 + part * 0.1, "Getting the word timing model"),
        transcript::Stage::Waiting => report(0.0, "Waiting for the other recognition"),
    };
    let store = &host.transcripts;
    if measure_words {
        transcript::recognise(store, asset, &host.cache_dir, model, models, language, cancel, &mut stage)
    } else {
        transcript::recognise_estimated(store, asset, &host.cache_dir, model, models, language, cancel, &mut stage)
    }
}

/// One picture of `project`, or of a changed copy of it the editor wants to show before applying, at `t_us`.
pub fn frame(project: Project, t_us: i64, (width, height): (u32, u32), cache: &Path) -> Result<Value> {
    nuzky_session::validate(&project)?;
    let dir = cache.join("frames");
    std::fs::create_dir_all(&dir)?;
    static RENDERER: std::sync::Mutex<Option<Renderer>> = std::sync::Mutex::new(None);
    let mut renderer = RENDERER.lock().unwrap();
    if renderer.is_none() {
        *renderer = Some(self::renderer(cache)?);
    }
    let rgba =
        renderer.as_mut().context("renderer")?.render(&project, t_us, width & !1, height & !1, Wait::Exact, false)?;
    let path = dir.join(format!("{}.png", new_id()));
    write_png(&path, width & !1, height & !1, &rgba)?;
    Ok(json!(path))
}

/// Pictures of `project` spread over its length, or one still a third in, for the timeline and the export screen.
pub fn thumbs(
    kind: &'static str,
    mut project: Project,
    cache: PathBuf,
    count: usize,
    (width, height): (u32, u32),
) -> Result<Value> {
    // The filmstrip shows the main track's own pictures, without the captions, texts and overlays above it.
    if kind == "thumbs" {
        project.tracks.retain(|track| track.id == nuzky_engine::edit::MAIN_TRACK);
    }
    jobs::spawn(kind, move |cancel, report| {
        let mut renderer = renderer(&cache)?;
        let dir = cache.join("thumbs");
        std::fs::create_dir_all(&dir)?;
        for old in std::fs::read_dir(&dir)?.flatten() {
            if old.file_name().to_string_lossy().starts_with(&format!("{kind}-")) {
                std::fs::remove_file(old.path()).ok();
            }
        }
        let duration = project.duration_us();
        let mut paths = Vec::new();
        for index in 0..count {
            jobs::check(cancel)?;
            let t = if count == 1 { duration / 3 } else { duration * index as i64 / count as i64 };
            let rgba = renderer.render(&project, t, width, height, Wait::Exact, false)?;
            let path = dir.join(format!("{kind}-{}-{index}.png", new_id()));
            write_png(&path, width, height, &rgba)?;
            paths.push(path);
            report((index + 1) as f32 / count as f32, "Drawing thumbnails");
        }
        Ok(json!(paths))
    })
}
