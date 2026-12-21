//! Projects on the phone and the slow work on them: the list, new projects, export, pictures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use nuzky_core::library::{Library, Shell, key};
use nuzky_core::storage;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::export::{ExportOptions, Quality, export_size, hardware_bits_per_pixel, hardware_hevc};
use nuzky_engine::model::{Asset, Project, ThumbnailFormat};
use nuzky_engine::recap::RecapOptions;
use nuzky_engine::render::{Pending, Renderer, Wait};
use nuzky_session::host::Host;
use nuzky_session::store;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::{Value, json};

use crate::jobs;

/// A renderer for pictures the editor shows. A clip whose person is not found yet shows as recorded, as in the
/// preview.
pub fn renderer(cache: &Path) -> Result<Renderer> {
    let mut renderer = Renderer::new()?;
    renderer.use_mattes(cache.to_path_buf(), Pending::Original);
    Ok(renderer)
}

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

/// The library of the phone, whose posters are kept in `cache`. The phone keeps no AI chats and has no Trash.
pub fn library(cache: PathBuf) -> Library {
    Library::new(Shell {
        cache,
        chats_dir: None,
        to_trash: |_| bail!("The phone has no Trash."),
        remove_empty: false,
        forget_names: |_| {},
    })
}

/// Every project that can be read, newest first, as the computer's home screen lists it, with its picture once one is
/// made: its cover, or a frame just after the start. `missing` says whether any of its media files are gone.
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
    for mut entry in library.list(&open.map(key).unwrap_or_default()).projects {
        let broken = entry.state == Some("broken");
        if broken {
            let Ok(project) = store::load(Path::new(&entry.path)) else { continue };
            entry.missing = project.assets.iter().filter(|a| !Path::new(&a.path).exists()).count();
            (entry.width, entry.height) = (project.canvas.width, project.canvas.height);
            entry.duration_us = project.duration_us();
            entry.name = project.name;
        }
        let file = library.poster_file(&entry);
        let draft = file.with_extension("draft.png");
        if !broken && !file.exists() && entry.duration_us > 0 && entry.missing == 0 && !library.poster_failed(&entry) {
            undrawn.push((PathBuf::from(&entry.path), draft.clone()));
        }
        let poster = [file, draft].into_iter().find(|f| f.exists());
        let mut value = serde_json::to_value(&entry)?;
        value["path"] = json!(Path::new(&entry.path).file_name().map(|name| dir.join(name)));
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
    Ok(json!(list))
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
    let asset = nuzky_core::sample::install(&store::data_dir(), &TranscriptStore::open()?)?;
    let project = store::project_from_media(nuzky_core::sample::PROJECT, vec![asset])?;
    let path = store::new_project_path();
    store::create(&path, &project)?;
    Ok(path)
}

/// Removes what Nuzky can make again from the videos, by the computer's rules: files still being written, those
/// whose lock another job holds and the log stay, and nothing is removed while a job uses the cache.
pub fn clear_cache(cache: &Path) -> Result<()> {
    let mut kinds = jobs::JOBS.kinds();
    let downloading_sound = kinds.iter().any(|kind| kind == "soundPreview");
    kinds.retain(|kind| kind != "soundPreview");
    let blocked =
        storage::blocked(&storage::Busy { editing: false, jobs: &kinds, downloading_sound, youtube_open: false });
    storage::clear_whole(cache, &blocked, &[]).map_err(anyhow::Error::msg)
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

/// Exports the open project, checked and run as the desktop exports; once it is out, the style learns from it.
pub fn export(
    host: &Host,
    cache: PathBuf,
    out: PathBuf,
    resolution: Option<u32>,
    fps: Option<u32>,
    quality: Quality,
) -> Result<Value> {
    nuzky_core::export::check_destination(&out, false).map_err(anyhow::Error::msg)?;
    let project = host.session.state()?.project;
    let options = export_options(&project, resolution, fps, quality)?;
    let bytes = export_bytes(&project, &options)?;
    let need = bytes + bytes / 5;
    if let Some(free) = out.parent().and_then(nuzky_core::speech::free_bytes)
        && free < need
    {
        bail!("NO_SPACE: {need} {free}");
    }
    let export = nuzky_core::export::prepare(host, out, options, false, false).map_err(anyhow::Error::msg)?;
    jobs::spawn("export", move |cancel, report| {
        let out = export.out.clone();
        let exported = export.run(&cache, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()), || {})?;
        Ok(json!({
            "path": out, "bytes": std::fs::metadata(&out)?.len(), "codec": codec(&exported.options),
            "note": exported.note,
        }))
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
