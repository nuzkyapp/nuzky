//! Projects on the phone and the slow work on them: the list, new projects, models, export, captions, thumbnails.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{CaptionGrouping, VAD_MODEL, align_model, models_dir};
use nuzky_core::export::Export;
use nuzky_core::library::{Library, Shell, UNTITLED, key};
use nuzky_core::storage;
use nuzky_engine::edit::{CaptionPreset, EditCmd, caption_preset, new_id};
use nuzky_engine::export::{ExportOptions, Quality, export_size, hardware_bits_per_pixel, hardware_hevc};
use nuzky_engine::model::{Asset, Project, ThumbnailFormat};
use nuzky_engine::recap::RecapOptions;
use nuzky_engine::render::{Pending, Renderer, Wait};
use nuzky_mcp::model_download::{self, Integrity, huggingface};
use nuzky_mcp::transcript;
use nuzky_session::host::Host;
use nuzky_session::store;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::{Value, json};

use crate::home::{data_marker, shown};
use crate::jobs::{self, Report};
use crate::platform;
use crate::trash;

/// A renderer for pictures the editor shows. A clip whose person is not found yet shows as recorded, as in the
/// preview.
pub fn renderer(cache: &Path) -> Result<Renderer> {
    let mut renderer = Renderer::new()?;
    nuzky_core::diagnostics::set_graphics(renderer.adapter_name());
    renderer.use_mattes(cache.to_path_buf(), Pending::Original);
    Ok(renderer)
}

/// The language whose word timing model the phone offers; recognition itself detects the language.
const TIMING_LANGUAGE: &str = "cs";

/// Points a project at Nuzky's folder where iOS keeps it now. iOS moves an app's folder when the app is updated or
/// installed again, so the media Nuzky keeps there, which projects name by full path, would look deleted.
pub fn relocate(project: &Path) -> Result<()> {
    let data = store::data_dir();
    let here = format!("{}/", data.display());
    let marker = data_marker(&data);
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

/// The library of the phone, whose posters are kept in `cache`.
pub fn library(cache: PathBuf) -> Library {
    Library::new(Shell {
        cache,
        chats_dir: Some(nuzky_core::agent_panel::chats_dir),
        to_trash: trash::take,
        remove_empty: true,
        forget_names: nuzky_core::telemetry::forget_names,
    })
}

/// Every project, newest first, and the collections, as the computer's home screen lists them, each project with its
/// picture once one is made: its cover, or a frame just after the start. `missing` says whether any of its media files
/// are gone.
pub fn projects(library: &Arc<Library>, open: Option<&Path>) -> Result<Value> {
    let dir = store::projects_dir();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|x| x == store::EXTENSION)
            && let Err(error) = relocate(&path)
        {
            log::warn!("moving {}: {error:#}", path.display());
        }
    }
    let mut undrawn = Vec::new();
    let mut list = Vec::new();
    let listing = library.list(&open.map(key).unwrap_or_default());
    for mut entry in listing.projects {
        let broken = entry.state == Some("broken");
        if broken && let Ok(project) = store::load(Path::new(&entry.path)) {
            entry.name = project.name;
        }
        let file = library.poster_file(&entry);
        let draft = file.with_extension("draft.png");
        if !broken && !file.exists() && entry.duration_us > 0 && entry.missing == 0 && !library.poster_failed(&entry) {
            undrawn.push((PathBuf::from(&entry.path), draft.clone()));
        }
        let poster = [file, draft].into_iter().find(|f| !broken && f.exists());
        let mut value = serde_json::to_value(&entry)?;
        value["path"] = json!(shown(&entry.path));
        value["poster"] = json!(poster);
        value["missing"] = json!(entry.missing > 0);
        list.push(value);
    }
    if !undrawn.is_empty() {
        let library = library.clone();
        let drawing = jobs::spawn("posters", move |cancel, _| {
            let mut drawn = 0;
            for (path, draft) in undrawn {
                jobs::check(cancel)?;
                match library.poster_picture(&path) {
                    Ok(Some(picture)) if !picture.provisional => drawn += 1,
                    Ok(Some(picture)) if std::fs::read(&draft).ok().as_ref() != Some(&picture.png) => {
                        match write_draft(&draft, &picture.png) {
                            Ok(()) => drawn += 1,
                            Err(error) => log::warn!("no draft poster for {}: {error:#}", path.display()),
                        }
                    }
                    Ok(_) => {}
                    Err(error) => log::warn!("no poster for {}: {error:#}", path.display()),
                }
            }
            Ok(json!({ "drawn": drawn }))
        });
        if let Err(error) = drawing {
            log::info!("posters: {error:#}");
        }
    }
    Ok(json!({ "projects": list, "collections": listing.collections, "notice": listing.notice }))
}

fn write_draft(file: &Path, png: &[u8]) -> Result<()> {
    std::fs::create_dir_all(file.parent().context("poster folder")?)?;
    let part = file.with_extension("part");
    std::fs::write(&part, png)?;
    std::fs::rename(&part, file)?;
    Ok(())
}

pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Makes a project of `media` in Nuzky's projects folder, in `format` (`9:16`, `16:9`, `1:1` or `original`). It starts
/// untitled as on the desktop, so the AI may name it after what is said in it.
pub fn create(media: &[PathBuf], format: &str) -> Result<PathBuf> {
    let assets = media.iter().map(|path| nuzky_engine::media::probe(path, new_id())).collect::<Result<Vec<Asset>>>()?;
    let mut project = store::project_from_media(UNTITLED, assets)?;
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

/// A new project of the sample video, whose words are known, so captions work before any model is on the phone. As on
/// the desktop it lies outside the projects folder, never shows among the projects, and the earlier ones go.
pub fn sample_project() -> Result<PathBuf> {
    log::info!(target: "action", "open the sample video");
    let data = store::data_dir();
    let asset = nuzky_core::sample::install(&data, &TranscriptStore::open()?)?;
    let project = store::project_from_media(nuzky_core::sample::PROJECT, vec![asset])?;
    let path = nuzky_core::sample::tour_project(&data.join("tour"));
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
            "needsGb": platform::lacks_memory(integrity.size),
        })).collect::<Vec<_>>(),
        "voiceDetector": {
            "bytes": transcript::VAD_INTEGRITY.size,
            "installed": installed(&dir.join(VAD_MODEL), transcript::VAD_INTEGRITY.size),
        },
        "wordTiming": { "bytes": aligner.size, "installed": installed(&dir.join(aligner.file), aligner.size) },
    })
}

/// Fails with `NO_SPACE: <needed> <free>` when what is left to download of `files`, each named with its size, does not
/// fit on the phone.
pub fn check_room(files: impl IntoIterator<Item = (PathBuf, u64)>) -> Result<()> {
    let need: u64 = files.into_iter().map(|(path, size)| transcript::missing_model_bytes(&path, size)).sum();
    if let Some(free) = nuzky_core::speech::free_bytes(&models_dir())
        && free < need
    {
        bail!("NO_SPACE: {need} {free}");
    }
    Ok(())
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
        check_room(files.iter().map(|(_, path, integrity)| (path.clone(), integrity.size)))?;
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

/// Removes what Nuzky can make again from the videos, by the computer's rules: what the `open` project uses, files
/// still being written, those whose lock another job holds and the log stay, and nothing is removed while the AI edits
/// or a job uses the cache.
pub fn clear_cache(cache: PathBuf, open: Option<Arc<Host>>) -> Result<Value> {
    let state = open.map(|host| host.session.state()).transpose()?;
    let editing = crate::ai::working() || state.as_ref().is_some_and(|state| state.open_run.is_some());
    let mut kinds = jobs::JOBS.kinds();
    let downloading_sound = kinds.iter().any(|kind| kind == "soundPreview");
    kinds.retain(|kind| kind != "soundPreview");
    let blocked = storage::blocked(&storage::Busy { editing, jobs: &kinds, downloading_sound, youtube_open: false });
    let keep = state.map(|state| storage::kept(&cache, &state.project.assets)).unwrap_or_default();
    jobs::spawn("library", move |_, _| {
        storage::clear_whole(&cache, &blocked, &keep).map_err(anyhow::Error::msg)?;
        Ok(json!(storage::size(&cache)))
    })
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

/// The settings of an export: the short side, the frame rate and the quality.
pub type Settings = (Option<u32>, Option<u32>, Quality);

/// An export of the project of `host` to `out`, checked as the desktop checks it, and the space it needs with a margin.
pub fn prepare_export(host: &Host, out: PathBuf, (resolution, fps, quality): Settings) -> Result<(Export, u64)> {
    nuzky_core::export::check_destination(&out, false).map_err(anyhow::Error::msg)?;
    let project = host.session.state()?.project;
    let options = export_options(&project, resolution, fps, quality)?;
    let bytes = export_bytes(&project, &options)?;
    let export = nuzky_core::export::prepare(host, out, options, false, false).map_err(anyhow::Error::msg)?;
    Ok((export, bytes + bytes / 5))
}

/// `NO_SPACE:` with what is needed and what is free, when `need` bytes do not fit beside `out`.
pub fn check_space(out: &Path, need: u64) -> Result<()> {
    match out.parent().and_then(nuzky_core::speech::free_bytes) {
        Some(free) if free < need => bail!("NO_SPACE: {need} {free}"),
        _ => Ok(()),
    }
}

/// Exports the open project, checked and run as the desktop exports; once it is out, the style learns from it.
pub fn export(host: &Host, cache: PathBuf, out: PathBuf, settings: Settings) -> Result<Value> {
    let (export, need) = prepare_export(host, out, settings)?;
    check_space(&export.out, need)?;
    jobs::spawn("export", move |cancel, report| {
        let out = export.out.clone();
        let exported = export.run(&cache, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()), || {})?;
        Ok(json!({
            "path": out, "bytes": std::fs::metadata(&out)?.len(), "codec": codec(&exported.options),
            "note": exported.note,
        }))
    })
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

/// The project's cover in `format` as a JPEG at its full size, checked and drawn as the desktop exports it.
pub fn export_cover(project: Project, format: ThumbnailFormat, out: PathBuf, cache: PathBuf) -> Result<Value> {
    let export = nuzky_core::cover::CoverExport::prepare(project, format, out, false).map_err(anyhow::Error::msg)?;
    jobs::spawn("cover-export", move |cancel, report| {
        let (rendered, bytes) = export.run(&cache, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()))?;
        Ok(json!({ "path": export.out, "bytes": bytes, "width": rendered.width, "height": rendered.height }))
    })
}

/// What the export's done screen offers besides the video: the project's cover, the one in the project's
/// shape first, and whether a recap of the cut can be made, which needs a cut and no person outlines.
pub fn export_extras(host: &Host) -> Result<Value> {
    let project = host.session.state()?.project;
    let tall = project.canvas.height >= project.canvas.width;
    let mut covers: Vec<_> = project.thumbnails.iter().map(|t| t.format).collect();
    covers.sort_by_key(|f| (*f == ThumbnailFormat::Cover9x16) != tall);
    let recap = nuzky_core::recap::build(host, None)
        .ok()
        .filter(|(r, _)| !r.cuts.is_empty() && nuzky_engine::matte::prepared(&host.cache_dir, &r.after));
    Ok(json!({ "cover": covers.first(), "recap": recap.is_some() }))
}

/// The recap of the cut with its end card, checked and made as the desktop's Recap export makes it.
pub fn export_recap(host: Arc<Host>, cache: PathBuf, out: PathBuf) -> Result<Value> {
    nuzky_core::export::check_destination(&out, false).map_err(anyhow::Error::msg)?;
    let (recap, _) = nuzky_core::recap::build(&host, None)?;
    ensure!(!recap.cuts.is_empty(), "Cut something first: a recap shows what the edit removed.");
    nuzky_core::recap::check_sources(&recap, &host.session.state()?.project, &out)?;
    let duration_us = nuzky_engine::recap::duration_us(&recap, true);
    jobs::spawn("recap", move |cancel, report| {
        let options = RecapOptions { end_card: true, replace_existing: false };
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        nuzky_core::recap::render(recap, &cache, &out, &options, cancel, report, &mut || {})?;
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
        0 => nuzky_core::speech::grouping(None, None),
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

static RENDERER: std::sync::Mutex<Option<Renderer>> = std::sync::Mutex::new(None);

/// Gives back the memory of the renderer `frame` keeps, unless it draws right now; the next frame makes it again.
pub fn forget_renderer() {
    if let Ok(mut renderer) = RENDERER.try_lock() {
        *renderer = None;
    }
}

/// One picture of `project`, or of a changed copy of it the editor wants to show before applying, at `t_us`.
pub fn frame(project: Project, t_us: i64, (width, height): (u32, u32), cache: &Path) -> Result<Value> {
    nuzky_session::validate(&project)?;
    let dir = cache.join("frames");
    std::fs::create_dir_all(&dir)?;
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
