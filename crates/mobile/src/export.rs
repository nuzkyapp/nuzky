//! The export screen: the video or its sound alone with the desktop's settings, the recap of a cut, and the cut as a
//! timeline with its media, for another editor.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use nuzky_core::export::{ExportRequest, caption_files};
use nuzky_engine::edit::new_id;
use nuzky_engine::export::{
    ExportOptions, Quality, VideoCodec, export_fps, export_size, hdr_opens, hdr_unavailable, span,
};
use nuzky_engine::model::Project;
use nuzky_engine::recap::RecapOptions;
use nuzky_mcp::editors::{self, Carried, Format};
use nuzky_mcp::phone::in_hardware;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::{Value, json};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::args::{Area, Args};
use crate::jobs::{self, Report};
use crate::open::Open;
use crate::work::{bytes_per_second, check_space, encoder, prepare};

pub const AREA: Area = Area { free: |_, _| None, app: |_, _, _| None, project };

/// The short questions the export screen asks as its settings change.
const FACTS: &str = "exportFacts";

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let answer = match method {
        "exportOffers" => offers,
        "exportEstimate" => estimate,
        "export" => export,
        "recapInfo" => recap_info,
        "exportRecap" => recap,
        "timelinePlan" => timeline_plan,
        "exportTimeline" => timeline,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| answer(args, open, cache)))
}

/// What the open project can export: why not in HDR, the models an export downloads first, and the `.srt` files its
/// captions make, by the name `name` of the video.
fn offers(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (project, transcripts, cache) = (open.project()?, open.host.transcripts.clone(), cache.to_path_buf());
    let base = PathBuf::from(format!("{}.mp4", args.text("name")?));
    jobs::spawn(FACTS, move |_, _| {
        let captions = caption_files(&project, &transcripts, &base).map_err(anyhow::Error::msg)?;
        Ok(json!({
            "hdr": hdr_unavailable(&project),
            "models": nuzky_core::vision::export_models(&project, &cache),
            "captions": captions.iter().map(|(path, _)| path).collect::<Vec<_>>(),
        }))
    })
}

/// The codec a video with `options` goes out in, about how many bytes a second of it takes at each quality, and why the
/// phone cannot write it.
fn estimate(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let project = open.project()?;
    let request: ExportRequest = args.read("options")?;
    jobs::spawn(FACTS, move |_, _| {
        let options = in_hardware(&project, request.options(false))?;
        let bytes = |quality: Quality| {
            bytes_per_second(&project, &ExportOptions { crf: quality.crf(), ..options.clone() }, None)
        };
        let (w, h) = export_size(&project, &options)?;
        let opens = !options.hdr || hdr_opens((w, h, export_fps(&project, &options)));
        Ok(json!({
            "codec": codec(&options),
            "bytesPerSecond": {
                "small": bytes(Quality::Small)?,
                "recommended": bytes(Quality::Recommended)?,
                "high": bytes(Quality::High)?,
            },
            "refused": (!opens).then_some("This phone can't write HDR at this resolution and frame rate."),
        }))
    })
}

fn codec(options: &ExportOptions) -> &'static str {
    match (options.hdr, options.codec) {
        (true, _) => "HEVC HDR",
        (_, VideoCodec::Hevc) => "HEVC",
        _ => "H.264",
    }
}

/// Exports the open project, or its sound alone, checked and run as the desktop exports; once a whole video is out, the
/// style learns from it. The job answers the file, what it is and what lies beside it.
fn export(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let request: ExportRequest = args.read("options")?;
    let out = PathBuf::from(args.text("path")?);
    let (export, need) = prepare(&open.host, out, request.options(false), request.srt, request.chapters)?;
    check_space(&export.out, need)?;
    let cache = cache.to_path_buf();
    let kind = if request.audio_only { "exportSound" } else { "export" };
    let id = new_id();
    let work = move |cancel: &AtomicBool, report: Report| {
        let _encoder = if export.options.audio_only { None } else { Some(encoder(cancel, report)?) };
        let (out, project) = (export.out.clone(), export.project.clone());
        let done = export.run(&cache, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()), || {})?;
        let span = span(&project, &done.options)?;
        let (width, height) = export_size(&project, &done.options)?;
        let credits = Some(nuzky_engine::credits::credits_path(&out)).filter(|path| path.exists());
        let texts = done.options.captions.iter().chain(&done.options.chapters).map(|(path, _)| path.clone());
        Ok(json!({
            "path": out, "bytes": std::fs::metadata(&out)?.len(), "durationUs": span.end - span.start,
            "width": width, "height": height, "fps": export_fps(&project, &done.options),
            "codec": (!done.options.audio_only).then(|| codec(&done.options)), "without": done.without, "beside": texts.chain(credits).collect::<Vec<_>>(),
        }))
    };
    jobs::spawn_as(format!("export:{id}"), format!("{kind}:{id}"), kind, work, || {})
}

/// What the recap of the run `runId`, or of everything cut since the import, would show.
fn recap_info(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, run) = (open.host.clone(), args.maybe_text("runId").map(str::to_owned));
    jobs::spawn(FACTS, move |_, _| Ok(json!(nuzky_core::recap::info(&host, run.as_deref())?)))
}

/// The recap of the cut, or with `runId` of what that AI run cut, checked and made as the desktop's Recap export makes
/// it.
fn recap(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let out = PathBuf::from(args.text("path")?);
    nuzky_core::export::check_destination(&out, false).map_err(anyhow::Error::msg)?;
    let (host, cache) = (open.host.clone(), cache.to_path_buf());
    let run = args.maybe_text("runId").map(str::to_owned);
    let options = RecapOptions { end_card: args.flag("endCard"), replace_existing: false };
    jobs::spawn("recap", move |cancel, report| {
        let (recap, _) = nuzky_core::recap::build(&host, run.as_deref())?;
        ensure!(!recap.cuts.is_empty(), "Cut something first: a recap shows what the edit removed.");
        nuzky_core::recap::check_sources(&recap, &host.session.state()?.project, &out)?;
        drop(host);
        let duration_us = nuzky_engine::recap::duration_us(&recap, options.end_card);
        let _encoder = encoder(cancel, report)?;
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let note = nuzky_core::recap::render(recap, &cache, &out, &options, cancel, report, &mut || {})?;
        Ok(json!({ "path": out, "bytes": std::fs::metadata(&out)?.len(), "durationUs": duration_us, "note": note }))
    })
}

/// The open project as a timeline for another editor.
struct Timeline {
    project: Project,
    folder: PathBuf,
    transcripts: TranscriptStore,
    format: Format,
    /// The timeline file's name.
    file: String,
}

impl Timeline {
    fn new(args: &Args, open: &Open) -> Result<Self> {
        let file = format!("{}.{}", args.text("name")?, args.text("format")?);
        Ok(Self {
            project: open.project()?,
            folder: open.path.parent().map(Path::to_path_buf).unwrap_or_default(),
            transcripts: open.host.transcripts.clone(),
            format: Format::of(Path::new(&file)).context("format is xml, fcpxml or otio")?,
            file,
        })
    }

    /// The language spoken; unknown, as when a file is missing, only leaves it out of the captions' names.
    fn speech(&self) -> Option<String> {
        nuzky_mcp::transcript::heard_language(&self.project, &self.transcripts).ok().flatten()
    }

    /// Writes the timeline and its captions into `dir`, and with `zip`, the name of the folder in it and its path, packs
    /// them with their media.
    fn write(
        &self,
        dir: &Path,
        zip: Option<(&str, &Path)>,
        cancel: &AtomicBool,
        report: Report,
    ) -> Result<(Vec<PathBuf>, Vec<Carried>)> {
        let path = dir.join(&self.file);
        let speech = self.speech();
        let (exported, media) =
            editors::export_to_carry(&self.project, &self.folder, self.format, &path, speech.as_deref())?;
        let texts: Vec<PathBuf> = std::iter::once(exported.path).chain(exported.captions).collect();
        if let Some((name, out)) = zip {
            check_space(out, size(&media))?;
            pack(name, &texts, &media, out, cancel, report)?;
        }
        Ok((texts, media))
    }
}

/// What the timeline would hold: its captions, how many media files go with it and how big they are, and what stays in
/// Nuzky.
fn timeline_plan(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let t = Timeline::new(args, open)?;
    jobs::spawn(FACTS, move |_, _| {
        let path = Path::new(&t.file);
        let plan = editors::plan(&t.project, &t.folder, t.format, path, t.speech().as_deref())?;
        let media = editors::media_to_carry(&t.project, &t.folder, t.format, path)?;
        Ok(json!({
            "captions": plan.captions, "leftOut": plan.left_out, "files": media.len(), "bytes": size(&media),
        }))
    })
}

fn size(media: &[Carried]) -> u64 {
    media.iter().filter_map(|file| std::fs::metadata(&file.from).ok()).map(|meta| meta.len()).sum()
}

/// Writes the timeline and its captions into the new folder `dir`, and answers them with the media that goes into the
/// folder `mediaDir` beside them. With `zip` everything goes into that one file instead, to hand on.
fn timeline(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let t = Timeline::new(args, open)?;
    let (dir, name) = (PathBuf::from(args.text("dir")?), args.text("name")?);
    let zip = args.maybe_text("zip").map(PathBuf::from);
    jobs::spawn("timelineFile", move |cancel, report| {
        std::fs::create_dir_all(&dir)?;
        let written = t.write(&dir, zip.as_deref().map(|zip| (name.as_str(), zip)), cancel, report);
        if zip.is_some() || written.is_err() {
            std::fs::remove_dir_all(&dir).ok();
        }
        let (texts, media) = written?;
        let media: Vec<Value> = media.iter().map(|file| json!({ "path": file.from, "name": file.name })).collect();
        Ok(json!({ "texts": texts, "media": media, "mediaDir": editors::MEDIA_DIR, "path": zip }))
    })
}

/// Puts `texts` and the media beside them into the folder `name` of the new file `out`, as they are: video and sound do
/// not get smaller. A stopped or failed one is deleted.
fn pack(
    name: &str,
    texts: &[PathBuf],
    media: &[Carried],
    out: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> Result<()> {
    let total = size(media).max(1);
    let mut write = || {
        let mut zip = ZipWriter::new(File::create_new(out).context("Making the file to share")?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let beside =
            texts.iter().map(|path| (path, path.file_name().unwrap_or_default().to_string_lossy().into_owned()));
        let media = media.iter().map(|file| (&file.from, format!("{}/{}", editors::MEDIA_DIR, file.name)));
        let (mut done, mut chunk) = (0, vec![0; 1 << 20]);
        for (path, inside) in beside.chain(media) {
            let mut file = File::open(path).with_context(|| format!("Cannot read {}", path.display()))?;
            let large = file.metadata()?.len() >= u64::from(u32::MAX);
            zip.start_file(format!("{name}/{inside}"), options.large_file(large))?;
            loop {
                jobs::check(cancel)?;
                let read = file.read(&mut chunk)?;
                if read == 0 {
                    break;
                }
                zip.write_all(&chunk[..read])?;
                done += read as u64;
                report((done as f32 / total as f32).min(1.0), "Packing the media");
            }
        }
        zip.finish()?.sync_all()?;
        Ok(())
    };
    let written = write();
    if written.is_err() {
        std::fs::remove_file(out).ok();
    }
    written
}
