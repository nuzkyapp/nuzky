//! Headless Nuzky: inspect media, render single frames and export projects. `nuzky` runs it in a build from source, and
//! `nuzky-app cli` in an installed app, whose `nuzky` command starts that (command.rs).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::export::{
    Delivery, EncoderChoice, ExportOptions, Exported, Quality, VideoCodec, check_source_path, export_again,
};
use nuzky_engine::media::probe;
use nuzky_engine::model::{
    AssetKind, ChromaKey, Clip, ClipContent, Cutout, Ease, Equalizer, Keyframe, Masks, Room, RoomKind, Stabilize, Stem,
    ThumbnailFormat, TrackKind, Transform, VoiceEffect, VoiceEffectKind,
};
use nuzky_engine::thumbnail::ImageKind;
use nuzky_engine::{Pending, Project, Renderer, Wait, proxy};

pub mod command;
mod gallery;
mod style;
mod template;

const USAGE: &str = "Usage:
  nuzky version                           the version of this Nuzky, as --version does
  nuzky mcp (--project <path> | --current) [--allow-write] [--cache <dir>]
  nuzky probe <media>
  nuzky new <project.json> [<media>...]   empty project, or main-track project from media files
  nuzky new <project.json> --from <CapCut draft folder | timeline.otio>
      the draft or OpenTimelineIO timeline as a project; it stays as it was, and what did not come over is listed
  nuzky timeline <project.json> <out.otio | out.fcpxml | out.xml>
      the cut for another editor, its clips naming the original media: .otio is OpenTimelineIO, .fcpxml Final Cut
      Pro and DaVinci Resolve, .xml Premiere Pro; captions go beside it as .srt, and what does not come over is listed
  nuzky timelines <project.json>          the project's timelines as JSON, the open one marked
  nuzky timelines <project.json> add <name> [--size 1080x1920]
  nuzky timelines <project.json> duplicate <timeline> <name> [--size 1080x1920]
  nuzky timelines <project.json> rename <timeline> <name>
  nuzky timelines <project.json> delete <timeline>
  nuzky timelines <project.json> open <timeline>
      another video cut from the same media, with its own size, length and clips; <timeline> is a name or an id, and only
      open changes which one is open; every command that reads or changes a project works on the open one, or with
      --timeline <name or id> on another, which leaves the open one open
  nuzky frame <project.json> <seconds> <out.png> [width]
  nuzky bench <project.json> [width] [seconds] [--proxy]
      plays and scrubs the preview; --proxy first makes the preview proxies of heavy video and plays from them
  nuzky render <project.json> <out.mp4|out.mov> [resolution] [fps] [--preset <name>] [--codec <name>]
      [--quality high|recommended|small] [--bitrate <Mbps>] [--encoder auto|hardware|software] [--hdr] [--range <from> <to>] [--all-timelines]
      --codec: h264 (the default), hevc, av1, prores_422 or prores_4444, which has a transparent background; ProRes is
      saved as .mov, in 422 HQ, 422 or 422 LT by the quality
      --bitrate: the picture's average bit rate in megabits per second, in place of the quality, up to 500, or 100
      for av1; not for ProRes
      --encoder: auto, the default, takes the hardware encoder for hevc, av1 and ProRes where the computer has one, and
      software for h264 and HDR; one that fails is replaced by software
      --hdr: 10-bit HEVC in HLG, keeping the light of HDR footage; the project needs HDR footage
      --all-timelines: every timeline in turn, each to a file named after it: out - Timeline 1.mp4
      --range: only the timeline from <from> to <to> seconds, as it shows and plays there
      reels: Instagram Reels and TikTok, 1080x1920 at 30 fps, sound levelled to -14 LUFS (9:16 only)
      shorts: YouTube Shorts, 1080x1920 at project or given fps (max 60), sound levelled to -14 LUFS (9:16 only)
      youtube_1080p: YouTube, 1920x1080 at project or given fps (max 60), sound levelled to -14 LUFS (16:9 only)
      youtube_4k: YouTube, 3840x2160 at project or given fps (max 60), sound levelled to -14 LUFS (16:9 only)
      instagram_feed: Instagram feed, 1080x1350 at 30 fps, sound levelled to -14 LUFS (4:5 only)
      square: Square post, 1080x1080 at 30 fps, sound levelled to -14 LUFS (1:1 only)
      a preset leaves the sound under -14 LUFS where more would bring quiet music up to loud speech
      frame, bench, render, mask and thumbnail first find the person behind whom clip backgrounds go,
      downloading the person model when it is missing, measure how the camera of stabilized clips moved and make the
      copies of enhanced clips
  nuzky chroma-key <project.json> <clip id> [auto|#rrggbb|off] [--strength <0-1>] [--softness <0-1>] [--spill <0-1>]
      takes the green or blue screen out of a video or image clip and saves the project, which must not be open in
      Nuzky; auto, the default, finds the screen's colour; what is not given stays as the clip has it, 0.5 at first
  nuzky sound-effects <project.json> <clip id> [--voice <name>|off] [--strength <0-1>] [--room <name>|off]
      [--room-strength <0-1>] [--equalizer <bass> <mid> <treble>]
      changes how a clip with sound sounds and saves the project, which must not be open in Nuzky; what is not given
      stays as the clip has it. Voices: higher, lower, robot, telephone, megaphone, radio; rooms: echo, smallRoom,
      largeRoom, hall; the equalizer takes decibels from -12 to 12. The clip stays as long and as loud
  nuzky sound-effects <project.json> <clip id> [the same] --listen <before.wav> <after.wav>
      saves what the clip sounds like alone before and after, to listen to; changes nothing in the project
  nuzky cutout <project.json> <clip id> [keep|remove|off] [--at <seconds> [--object <x,y>]... [--not <x,y>]...]
      cuts an object out of a video or image clip and saves the project, which must not be open in Nuzky: marks it in the
      frame at that time of the timeline by points on it, and by points that are not it, each from the left and the top of
      the clip's whole upright picture, 0 to 1; without points the object is not in the picture there; keep, the default,
      keeps the object and takes out everything else, remove the other way round, off shows the clip as recorded;
      downloads the model first, follows the object through the clip and prints where it is not sure of the outline and
      where it does not see the object, in seconds, to mark it there too
  nuzky stabilize <project.json> <clip id> [smooth|tripod|off] [--strength <0-1>]
      takes the camera's shake out of a video clip, or holds it still as on a tripod, and saves the project, which must
      not be open in Nuzky; prints how much the picture is enlarged and how much it shakes before and after
  nuzky enhance <project.json> <clip id> [on|off]
      shows an enlarged, sharper copy of a small or old video or image clip, or the original again, and saves the
      project, which must not be open in Nuzky; downloads the model first and prints how much sharper it came out
  nuzky enhance <project.json> <clip id> --compare <seconds> <before.png> <after.png>
      the picture at that time of the timeline before and after, with about how long the clip would take; changes nothing
  nuzky clip-masks <project.json> <clip id> [<masks JSON | @file | -> | off]
      the masks of a video or image clip as JSON, those of its first keyframe when it has any; with a list, that of a
      file or of the standard input, the clip shows through those shapes instead, in every keyframe alike, and the
      project is saved, which must not be open in Nuzky; off shows the whole picture. Up to 8, in the order they apply, each as agents send them:
      [{\"kind\":\"heart\",\"width\":0.6,\"height\":0.4},{\"kind\":\"circle\",\"mode\":\"subtract\",\"feather\":0.1}]
      kinds: circle, rectangle, linear, mirror, heart, star, path with its points; the rest as `nuzky mcp` describes it
  nuzky curve <project.json> <clip id> <keyframe | all> <linear | easeIn | easeOut | smooth | x1,y1,x2,y2>
      how a clip moves from a keyframe, 1 being its first, to the next one, or between all of them, and saves the
      project, which must not be open in Nuzky; the numbers are those of a CSS cubic-bezier, x from 0 to 1 and y from
      -0.6 to 1.6, where a y over 1 overshoots: 0.34,1.56,0.64,1
  nuzky vision-models                     download the face, person and subject models
  nuzky vision-models scene               download the scene model of describe_clip and track_object
  nuzky vision-models separation          download the model of split-voice
  nuzky vision-models object              download the model of cutout
  nuzky vision-models enhance             download the model of enhance
  nuzky split-voice <project.json> [<clip id>...]
      splits the sound of the clips, or of every main-track clip, into clips of the voice and the background on audio
      tracks and saves the project, which must not be open in Nuzky; downloads the model first
  nuzky speech-models [<language>]        the models of transcripts and captions with their size, how many words they get
      wrong, how quick they are and the one for this computer and the language, such as cs, as JSON
  nuzky speech-models download <model id> [<language>]
      downloads a model and what recognising the language needs beside it; one that was stopped goes on
  nuzky speech-models remove <model id>   deletes a downloaded model; transcripts and captions made with it stay
  nuzky voices                            the voices of read-aloud as JSON: their languages, what each downloads and takes
                                          and whether it runs on this computer; a voice of your own is made in the app
                                          and read with --voice own
  nuzky voices download <voice id> [--agree-to-terms]
      downloads the model of a voice; one with terms of use prints them and is downloaded only with --agree-to-terms
  nuzky read-aloud <project.json> <text | @file | -> --voice <voice id> [--at <seconds>] [--captions]
      a voice reads the text, that of a file or of the standard input aloud on this computer; the speech goes on an audio
      track at <seconds>, 0 by default, with captions of its words when asked for, and the project is saved, which must
      not be open in Nuzky; downloads a light English voice first, the others have to be downloaded with nuzky voices
  nuzky read-aloud <project.json> <text | @file | -> --clip <clip id> [--voice <voice id>] [--captions]
      reads the changed text in place of a clip read aloud before; its captions follow the new words
  nuzky thumbnail-frames <project.json> [--format 9:16|16:9]
      frames worth a cover, best first, as JSON; downloads missing face models first
  nuzky mask <project.json> <seconds> <out.png>
      the subject of that frame as a grayscale alpha PNG; downloads the mask model first
  nuzky thumbnail <project.json> cover_9x16|youtube_16x9 <out.png|out.jpg>
      the project's cover or YouTube thumbnail at full size; downloads the mask model first when it needs one
  nuzky command add|remove
      makes `nuzky` run this copy of Nuzky in every terminal, or takes that back, as Settings › General › Terminal does;
      never replaces another program called nuzky
";

/// The value of a choice written as in the MCP tools, one of `names`; `read` is `serde_json::from_value`.
fn named<T>(
    what: &str,
    name: Option<&&str>,
    names: &str,
    read: fn(serde_json::Value) -> serde_json::Result<T>,
) -> Result<T> {
    let name = name.with_context(|| format!("--{what} needs a name: {names}"))?;
    read(serde_json::json!(name)).map_err(|_| anyhow::anyhow!("Unknown {what} {name}; use {names}"))
}

/// `[resolution] [fps]`, with the options of `nuzky render` anywhere among them.
fn render_options(rest: &[&str]) -> Result<ExportOptions> {
    let mut delivery = None;
    let mut codec = VideoCodec::default();
    let mut encoder = EncoderChoice::default();
    let mut quality = Quality::Recommended;
    let mut bitrate = None;
    let mut hdr = false;
    let mut range = None;
    let mut positional = Vec::new();
    let mut args = rest.iter();
    while let Some(&arg) = args.next() {
        if arg == "--hdr" {
            hdr = true;
        } else if arg == "--range" {
            let mut at = || -> Result<i64> {
                let seconds: f64 = args.next().context("--range needs <from> and <to> in seconds")?.parse()?;
                ensure!(seconds.is_finite(), "--range takes seconds");
                Ok((seconds * 1_000_000.0).round() as i64)
            };
            range = Some(nuzky_engine::edit::TimeRange { start_us: at()?, end_us: at()? });
        } else if arg == "--preset" {
            const NAMES: &str = "reels, shorts, youtube_1080p, youtube_4k, instagram_feed, square";
            delivery = Some(named::<Delivery>("preset", args.next(), NAMES, serde_json::from_value)?);
        } else if arg == "--codec" {
            codec = named("codec", args.next(), "h264, hevc, av1, prores_422, prores_4444", serde_json::from_value)?;
        } else if arg == "--quality" {
            quality = named("quality", args.next(), "high, recommended, small", serde_json::from_value)?;
        } else if arg == "--encoder" {
            encoder = named("encoder", args.next(), "auto, hardware, software", serde_json::from_value)?;
        } else if arg == "--bitrate" {
            let mbps: f64 = args.next().context("--bitrate needs megabits per second")?.parse()?;
            ensure!((0.1..=500.0).contains(&mbps), "--bitrate goes from 0.1 to 500 megabits per second");
            bitrate = Some((mbps * 1e6).round() as u32);
        } else {
            positional.push(arg);
        }
    }
    ensure!(positional.len() <= 2, "{USAGE}");
    Ok(ExportOptions {
        resolution: positional.first().map(|s| s.parse()).transpose().context("Resolution must be a number")?,
        fps: positional.get(1).map(|s| s.parse()).transpose().context("Frame rate must be a number")?,
        delivery,
        codec,
        encoder,
        crf: quality.crf(),
        bitrate,
        hdr,
        range,
        // The output path was typed on purpose, as with any command-line tool.
        replace_existing: true,
        replace_credits: true,
        ..ExportOptions::default()
    })
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nuzky")
}

/// The project at `path` on the timeline the command works on.
fn load(path: &str) -> Result<Project> {
    let mut project = read(path)?;
    match TIMELINE.get() {
        Some(named) => project.open(&project.find_timeline(named)?)?,
        None => say_timeline(&project),
    }
    Ok(project)
}

/// A project a newer Nuzky saved is read as far as this one understands it, and says so.
fn read(path: &str) -> Result<Project> {
    let opened = nuzky_session::store::read_valid(Path::new(path)).with_context(|| format!("Cannot open {path}"))?;
    if opened.newer() {
        let by = opened.saved_by.as_deref().map_or_else(|| "a newer Nuzky".into(), |v| format!("Nuzky {v}"));
        eprintln!(
            "Warning: {path} was saved by {by} with what this Nuzky ({}) doesn't know, which is left out here.",
            nuzky_engine::format::NUZKY_VERSION
        );
    }
    Ok(opened.project)
}

/// The timeline `--timeline` names, by its id or name; the project's open one when it is not given.
static TIMELINE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn say_timeline(project: &Project) {
    if project.has_timelines() {
        eprintln!(
            "This project has {} timelines; working on the open one, “{}”. --timeline <name or id> takes another.",
            project.timelines.len(),
            project.open_timeline().1
        );
    }
}

/// A project open for one command, on the timeline it works on. Closing it opens the user's own again.
struct Editing {
    session: nuzky_session::ProjectSession,
    back_to: Option<String>,
}

impl std::ops::Deref for Editing {
    type Target = nuzky_session::ProjectSession;
    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl Drop for Editing {
    fn drop(&mut self) {
        if let Some(open) = &self.back_to
            && let Err(error) = self.session.open_timeline(open).and_then(|_| self.session.flush())
        {
            eprintln!("Warning: the project stays open on another timeline: {error:#}");
        }
    }
}

fn open_to_edit(path: &Path, mode: nuzky_session::Mode) -> Result<Editing> {
    let session = nuzky_session::ProjectSession::open(path, mode, None)
        .with_context(|| format!("Cannot open {} for writing; close it in Nuzky first", path.display()))?;
    let project = session.state()?.project;
    let mut back_to = None;
    match TIMELINE.get() {
        Some(named) => {
            session.open_timeline(&project.find_timeline(named)?)?;
            back_to = Some(project.open_timeline().0.to_owned());
        }
        None => say_timeline(&project),
    }
    Ok(Editing { session, back_to })
}

/// `nuzky timelines`: the project's timelines as JSON, after the change asked for.
fn timelines(path: &Path, rest: &[&str]) -> Result<()> {
    if rest.is_empty() {
        let project = nuzky_session::store::read_valid(path)?.project;
        println!("{}", serde_json::to_string_pretty(&project.list_timelines())?);
        return Ok(());
    }
    let session = nuzky_session::ProjectSession::open(path, nuzky_session::Mode::Write, None)
        .with_context(|| format!("Cannot open {} for writing; close it in Nuzky first", path.display()))?;
    let project = session.state()?.project;
    let id = |named: &str| project.find_timeline(named);
    let size = |side: &[&str]| -> Result<(Option<u32>, Option<u32>)> {
        match side {
            [] => Ok((None, None)),
            ["--size", size] => {
                let (w, h) = size.split_once('x').context("--size is a width and a height, as 1080x1920")?;
                Ok((Some(w.parse()?), Some(h.parse()?)))
            }
            _ => bail!("{USAGE}"),
        }
    };
    let open = project.open_timeline().0.to_owned();
    let mut edits = match rest {
        ["open", which] => {
            session.open_timeline(&id(which)?)?;
            Vec::new()
        }
        ["add", name, rest @ ..] => {
            let (width, height) = size(rest)?;
            vec![EditCmd::AddTimeline { name: Some((*name).to_owned()), width, height }]
        }
        ["duplicate", which, name, rest @ ..] => {
            let (width, height) = size(rest)?;
            let name = Some((*name).to_owned());
            vec![EditCmd::DuplicateTimeline { timeline_id: id(which)?, name, width, height }]
        }
        ["rename", which, name] => {
            vec![EditCmd::RenameTimeline { timeline_id: id(which)?, name: (*name).to_owned() }]
        }
        ["delete", which] => vec![EditCmd::DeleteTimeline { timeline_id: id(which)? }],
        _ => bail!("{USAGE}"),
    };
    if matches!(rest[0], "add" | "duplicate") {
        edits.push(EditCmd::OpenTimeline { timeline_id: open });
    }
    if !edits.is_empty() {
        session.edit(edits, None, nuzky_session::Expect::default())?;
    }
    session.flush()?;
    println!("{}", serde_json::to_string_pretty(&session.state()?.project.list_timelines())?);
    session.disconnect()
}

/// `name` as a part of a file name.
fn in_file_name(name: &str) -> String {
    let safe: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
    safe.trim().trim_end_matches('.').to_owned()
}

/// `out` for each timeline with something on it: `out` itself, or with `all` one file each, named after its timeline.
fn renders(path: &str, out: &str, all: bool) -> Result<Vec<(Project, PathBuf)>> {
    if !all {
        return Ok(vec![(load(path)?, PathBuf::from(out))]);
    }
    let project = read(path)?;
    let out = Path::new(out);
    let stem = out.file_stem().context("Output needs a filename")?.to_string_lossy().into_owned();
    let extension = out.extension().context("The output needs an extension, such as .mp4")?.to_string_lossy();
    let mut taken = std::collections::HashSet::new();
    let mut found = Vec::new();
    for timeline in project.list_timelines() {
        if timeline.clips == 0 {
            eprintln!("“{}” is empty, so it is left out", timeline.name);
            continue;
        }
        let base = format!("{stem} - {}", in_file_name(&timeline.name));
        let name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|name| taken.insert(name.to_lowercase()))
            .expect("some number is free");
        found.push((project.viewing(&timeline.id)?, out.with_file_name(format!("{name}.{extension}"))));
    }
    ensure!(!found.is_empty(), "No timeline has anything on it");
    Ok(found)
}

/// Frames must fit the renderer's textures, like the canvas itself.
fn frame_size(project: &Project, width: u32) -> Result<(u32, u32)> {
    const SIDE: std::ops::RangeInclusive<u32> = 16..=7680;
    ensure!(SIDE.contains(&width), "Frame width must be 16..=7680 pixels");
    let height = (width as u64 * project.canvas.height as u64 / project.canvas.width as u64) as u32;
    ensure!(SIDE.contains(&height), "Frame height {height} must be 16..=7680 pixels; use another width");
    Ok((width, height))
}

/// Each plugin effect of the project this computer draws without, or in another version, and why.
fn warn_effects(project: &Project) {
    for issue in nuzky_engine::plugin_effects::issues(project) {
        eprintln!("Warning: {}", issue.sentence());
    }
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header()?.write_image_data(rgba)?;
    // Renaming over the destination leaves a hard-linked source file untouched.
    let tmp = path.with_file_name(format!(".nuzky-frame-{}.png", new_id()));
    let result = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.with_context(|| format!("Cannot write {}", path.display()))
}

fn resolved_path(path: &Path) -> Result<PathBuf> {
    const MAX_SYMLINKS: usize = 40;
    let mut path = path.to_path_buf();
    for _ in 0..MAX_SYMLINKS {
        if let Ok(target) = dunce::canonicalize(&path) {
            return Ok(target);
        }
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        match std::fs::read_link(&path) {
            Ok(target) => path = if target.is_absolute() { target } else { parent.join(target) },
            Err(_) => {
                return Ok(dunce::canonicalize(parent)?.join(path.file_name().context("Output needs a filename")?));
            }
        }
    }
    bail!("Too many symlinks in output path")
}

/// Resolve the parent while preserving the final directory entry, which export replaces.
fn absolute_entry(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Ok(dunce::canonicalize(parent)?.join(path.file_name().context("Output needs a filename")?))
}

fn check_render_output(project: &Path, out: &Path) -> Result<()> {
    let targets = [resolved_path(out)?, absolute_entry(out)?];
    let canonical = dunce::canonicalize(project)?;
    for base in [absolute_entry(project)?, canonical] {
        let mut prefix = base.file_name().context("Project needs a filename")?.to_os_string();
        prefix.push(".");
        for target in &targets {
            if target == &base
                || (target.parent() == base.parent()
                    && target
                        .file_name()
                        .is_some_and(|name| name.as_encoded_bytes().starts_with(prefix.as_encoded_bytes())))
                || target == &resolved_path(&base.with_extension("tmp"))?
            {
                bail!("Output would overwrite the project or its sidecar: {}", out.display());
            }
        }
        // Preserve protection of existing sidecars whose own symlinks point outside that namespace.
        for suffix in [".lock", ".checkpoint.json", nuzky_session::HISTORY_SUFFIX, ".tmp"] {
            let mut path = base.as_os_str().to_os_string();
            path.push(suffix);
            if targets.contains(&resolved_path(Path::new(&path))?) {
                bail!("Output would overwrite the project or its sidecar: {}", out.display());
            }
        }
    }
    Ok(())
}

/// Downloads whichever of `models` are missing, checking size and SHA-256, once ONNX Runtime has
/// loaded: models that could not run are not worth downloading.
fn install_models(models: &[nuzky_vision::models::Model]) -> Result<()> {
    nuzky_vision::runtime::require()?;
    let dir = nuzky_analysis::models_dir();
    let cancel = AtomicBool::new(false);
    for model in nuzky_vision::models::missing(models, &dir) {
        eprintln!("Downloading the {} ({} MB)", model.label, model.size.div_ceil(1_000_000));
        let mut shown = 0;
        let integrity = nuzky_mcp::model_download::Integrity { size: model.size, sha256: model.sha256 };
        nuzky_mcp::model_download::download(model.url, &model.path(&dir), integrity, &cancel, |done| {
            let pct = (done * 100.0) as u32;
            if pct >= shown + 10 {
                shown = pct;
                eprintln!("{pct}%");
            }
        })?;
    }
    Ok(())
}

/// Splits the sound of the clips `ids`, or of every main-track clip with sound, in the project file, and prints the new
/// clips as JSON.
fn split_voice(path: &Path, ids: &[&str]) -> Result<()> {
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let project = session.state()?.project;
    let heard = |clip: &Clip| match &clip.content {
        ClipContent::Media { asset_id, volume, .. } if *volume > 0.0 => {
            project.asset(asset_id).filter(|a| nuzky_engine::audio::has_audio(a))
        }
        _ => None,
    };
    let clips: Vec<&Clip> = match ids {
        [] => project.tracks[0].clips.iter().filter(|clip| heard(clip).is_some()).collect(),
        ids => {
            let find = |id: &&str| project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == **id);
            ids.iter().map(|id| find(id).with_context(|| format!("Unknown clip {id}"))).collect::<Result<_>>()?
        }
    };
    ensure!(!clips.is_empty(), "No clip on the main track has sound to split");
    let commands: Vec<_> = clips.iter().map(|clip| EditCmd::SplitSound { clip_id: clip.id.clone() }).collect();
    let mut after = project.clone();
    for command in &commands {
        after.apply(command.clone())?;
    }
    install_models(nuzky_vision::models::SEPARATION)?;
    let files: std::collections::BTreeMap<&str, _> =
        clips.iter().filter_map(|clip| heard(clip)).map(|asset| (asset.id.as_str(), asset)).collect();
    for asset in files.values() {
        let (start, mut shown) = (Instant::now(), 0);
        nuzky_engine::stems::ensure_stem(&cache_dir(), asset, Stem::Voice, |done| {
            let pct = (done * 100.0) as u32;
            if pct >= shown + 10 {
                shown = pct;
                eprintln!("{pct}%  Splitting voice and background");
            }
            Ok(())
        })?;
        let (took, long) = (start.elapsed().as_secs_f64(), asset.duration_us as f64 / 1e6);
        eprintln!("Split {long:.1} s of {} in {took:.1} s", asset.name);
    }
    let edited = session.edit(commands, None, nuzky_session::Expect::default())?;
    let made = edited.outcome.select.as_chunks::<2>().0;
    let split: Vec<_> =
        clips.iter().zip(made).map(|(clip, [voice, background])| serde_json::json!({"clipId": clip.id, "voice": voice, "background": background})).collect();
    println!("{}", serde_json::to_string_pretty(&split)?);
    session.flush()?;
    session.disconnect()?;
    Ok(())
}

/// The text given on the command line: itself, a file's as `@file`, or the standard input's as `-`.
fn given_text(arg: &str) -> Result<String> {
    if let Some(file) = arg.strip_prefix('@') {
        return std::fs::read_to_string(file).with_context(|| format!("Reading {file}"));
    }
    if arg == "-" {
        return std::io::read_to_string(std::io::stdin()).context("Reading the standard input");
    }
    Ok(arg.to_owned())
}

/// Downloads a speech model and what recognising `language` needs beside it.
fn download_speech_model(model: &str, language: &str) -> Result<()> {
    use nuzky_mcp::speech_models;
    let size = speech_models::check_setup(model, language)?;
    let mut shown = 0;
    speech_models::download_setup(model, size, language, &AtomicBool::new(false), &mut |done, phase| {
        let pct = (done * 100.0) as u32;
        if pct >= shown + 10 {
            shown = pct;
            eprintln!("{pct}%  {}", phase.unwrap_or_default());
        }
    })
}

/// Downloads a voice; one with terms of use only once whoever runs this agreed to them.
fn download_voice(id: &str, agree: bool) -> Result<()> {
    use nuzky_mcp::read_aloud;
    let voice = read_aloud::voice(id)?;
    read_aloud::require_here(&voice)?;
    if let Some(caution) = voice.caution {
        eprintln!("{caution}");
    }
    if let Some(terms) = voice.terms {
        eprintln!("\nThe voice {} comes under the {} licence:\n{}\n", voice.name, terms.name, terms.url);
        eprintln!("{} What it says is your responsibility.\nNever use it for:", terms.duty);
        terms.forbidden.iter().for_each(|never| eprintln!("  - {never}"));
        if agree {
            read_aloud::agree(&voice)?;
        }
        ensure!(
            read_aloud::agreed(&voice),
            "Run it again with --agree-to-terms to agree to these terms and download the voice"
        );
    }
    nuzky_mcp::model_download::check_room(read_aloud::left(&voice))
        .map_err(|e| anyhow::anyhow!("There is not enough free space for the voice; free up more: {e}"))?;
    install_models(&read_aloud::files(&voice))
}

/// Reads a text aloud into the project file, as one step, and prints the clip with the times of its words as JSON.
fn read_aloud(path: &Path, text: &str, rest: &[&str]) -> Result<()> {
    use nuzky_mcp::read_aloud::{self, Place};
    let (mut voice, mut at, mut clip, mut captions) = (None, None, None, false);
    let mut args = rest.iter();
    while let Some(&arg) = args.next() {
        let mut value = || args.next().copied().with_context(|| format!("{arg} needs a value"));
        match arg {
            "--voice" => voice = Some(read_aloud::voice(value()?)?),
            "--at" => at = Some((value()?.parse::<f64>().context("--at takes seconds")? * 1e6) as i64),
            "--clip" => clip = Some(value()?),
            "--captions" => captions = true,
            _ => bail!("{USAGE}"),
        }
    }
    ensure!(at.is_none() || clip.is_none(), "The speech keeps its place with --clip, so leave out --at");
    let text = given_text(text)?;
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let project = session.state()?.project;
    let place = match clip {
        Some(id) => {
            let (.., speech) = read_aloud::spoken(&project, id)
                .with_context(|| format!("Clip {id} is not in the project or was not read aloud from text"))?;
            if voice.is_none() {
                voice = Some(read_aloud::voice(&speech.voice)?);
            }
            Place::Instead(id.to_owned())
        }
        None => Place::At(at.unwrap_or(0)),
    };
    let voice = voice.context("Name a voice with --voice; `nuzky voices` lists them")?;
    read_aloud::check_text(&text, &voice)?;
    read_aloud::require_here(&voice)?;
    if voice.optional {
        nuzky_vision::models::require(&read_aloud::files(&voice), &nuzky_analysis::models_dir())?;
    }
    install_models(&voice.models())?;
    let (cache, cancel, start) = (cache_dir(), AtomicBool::new(false), Instant::now());
    let mut shown = 0;
    let made = read_aloud::make(&text, &voice, &cache, &cancel, &mut |now| {
        let done = match now {
            read_aloud::Reading::Waiting => return eprintln!("Waiting for another natural voice to finish"),
            read_aloud::Reading::At(done) => done,
        };
        let pct = (done * 100.0) as u32;
        if pct >= shown + 10 {
            shown = pct;
            eprintln!("{pct}%  Reading aloud");
        }
    })?;
    let transcripts = nuzky_session::transcripts::TranscriptStore::open()?;
    let asset = read_aloud::keep(&made, &text, &voice, &transcripts)?;
    let edited = read_aloud::plan(&project, &project, &asset, &place, captions, (&transcripts, &cache), &cancel)
        .and_then(|commands| session.edit(commands, None, nuzky_session::Expect::default()));
    if let Err(error) = edited {
        std::fs::remove_file(&asset.path).ok();
        return Err(error);
    }
    eprintln!("Read {:.1} s aloud in {:.1} s", asset.duration_us as f64 / 1e6, start.elapsed().as_secs_f64());
    println!(
        "{}",
        serde_json::to_string_pretty(&read_aloud::answer(&session.state()?.project, &asset, &transcripts)?)?
    );
    session.flush()?;
    session.disconnect()?;
    Ok(())
}

/// Sets, changes or removes the chroma key of one clip in the project file.
fn chroma_key(path: &Path, clip_id: &str, rest: &[&str]) -> Result<()> {
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let project = session.state()?.project;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let clip = clip.with_context(|| format!("Unknown clip {clip_id}"))?;
    let ClipContent::Media { chroma_key: now, .. } = &clip.content else {
        bail!("Only video and image clips have a screen")
    };
    let (mut color, mut strength, mut softness, mut spill) = match now {
        ChromaKey::None => (None, 0.5, 0.5, 0.5),
        ChromaKey::Color { color, strength, softness, spill } => (Some(color.clone()), *strength, *softness, *spill),
    };
    let mut off = false;
    let mut args = rest.iter();
    while let Some(&arg) = args.next() {
        let value = match arg {
            "--strength" => &mut strength,
            "--softness" => &mut softness,
            "--spill" => &mut spill,
            "off" => {
                off = true;
                continue;
            }
            "auto" => {
                color = None;
                continue;
            }
            _ => {
                let hue = nuzky_engine::model::parse_color(arg);
                ensure!(arg.starts_with('#'), "{USAGE}");
                ensure!(nuzky_engine::key::has_hue([hue[0], hue[1], hue[2]]), "{arg} is too grey for a screen");
                color = Some(arg.to_owned());
                continue;
            }
        };
        *value = args.next().with_context(|| format!("{arg} needs a number from 0 to 1"))?.parse()?;
        ensure!((0.0..=1.0).contains(value), "{arg} takes a number from 0 to 1");
    }
    let key = if off {
        ChromaKey::None
    } else {
        let color = match color {
            Some(color) => color,
            None => nuzky_engine::key::find_screen(&cache_dir(), &project, clip_id)?
                .context("No green or blue screen fills enough of the clip; give its colour as #rrggbb")?,
        };
        ChromaKey::Color { color, strength, softness, spill }
    };
    println!("{}", serde_json::to_string(&key)?);
    let edit = serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip_id, "chromaKey": key}))?;
    session.edit(vec![edit], None, nuzky_session::Expect::default())?;
    session.flush()?;
    session.disconnect()?;
    Ok(())
}

/// Changes the voice, the equalizer and the room of one clip in the project file, or only saves how it would sound.
fn sound_effects(path: &Path, clip_id: &str, rest: &[&str]) -> Result<()> {
    let mut edit = serde_json::json!({"type": "updateClip", "clipId": clip_id});
    let mut listen = None;
    let (mut voice, mut room) = (None, None);
    let (mut strength, mut room_strength) = (None, None);
    let mut args = rest.iter();
    while let Some(&arg) = args.next() {
        let mut next = |what: &str| args.next().copied().with_context(|| format!("{arg} needs {what}"));
        let kind = |name: &str| if name == "off" { "none".to_owned() } else { name.to_owned() };
        match arg {
            "--voice" => {
                const NAMES: &str = "higher, lower, robot, telephone, megaphone, radio, off";
                let name = kind(next(NAMES)?);
                voice = Some(named("voice", Some(&name.as_str()), NAMES, serde_json::from_value::<VoiceEffectKind>)?);
            }
            "--room" => {
                const NAMES: &str = "echo, smallRoom, largeRoom, hall, off";
                let name = kind(next(NAMES)?);
                room = Some(named("room", Some(&name.as_str()), NAMES, serde_json::from_value::<RoomKind>)?);
            }
            "--strength" | "--room-strength" => {
                let value: f32 = next("a number from 0 to 1")?.parse()?;
                ensure!((0.0..=1.0).contains(&value), "{arg} takes a number from 0 to 1");
                *if arg == "--strength" { &mut strength } else { &mut room_strength } = Some(value);
            }
            "--equalizer" => {
                let mut band = || -> Result<f32> {
                    let db: f32 = next("three numbers from -12 to 12: bass, mid and treble")?.parse()?;
                    ensure!(db.abs() <= Equalizer::MAX_DB, "--equalizer takes decibels from -12 to 12");
                    Ok(db)
                };
                let equalizer = Equalizer { bass_db: band()?, mid_db: band()?, treble_db: band()? };
                edit["equalizer"] = serde_json::to_value(equalizer)?;
            }
            "--listen" => {
                listen = Some([PathBuf::from(next("two .wav files")?), PathBuf::from(next("two .wav files")?)])
            }
            _ => bail!("{USAGE}"),
        }
    }
    let mode = if listen.is_some() { nuzky_session::Mode::ReadOnly } else { nuzky_session::Mode::Write };
    let session = open_to_edit(path, mode)?;
    let project = session.state()?.project;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let clip = clip.with_context(|| format!("Unknown clip {clip_id}"))?;
    let ClipContent::Media { voice_effect: now, room: now_in, .. } = &clip.content else {
        bail!("Only clips with sound have sound effects")
    };
    if voice.is_some() || strength.is_some() {
        let kind = voice.unwrap_or(now.kind);
        let kept = if kind == now.kind { now.strength } else { VoiceEffect::default().strength };
        edit["voiceEffect"] = serde_json::to_value(VoiceEffect { kind, strength: strength.unwrap_or(kept) })?;
    }
    if room.is_some() || room_strength.is_some() {
        let kind = room.unwrap_or(now_in.kind);
        let kept = if kind == now_in.kind { now_in.strength } else { Room::default().strength };
        edit["room"] = serde_json::to_value(Room { kind, strength: room_strength.unwrap_or(kept) })?;
    }
    let edit: EditCmd = serde_json::from_value(edit)?;
    let mut after = project.clone();
    after.apply(edit.clone())?;
    if let Some(files) = listen {
        for (project, out) in [&project, &after].into_iter().zip(files) {
            check_render_output(path, &out)?;
            export_alone(project, clip_id, &out)?;
        }
    } else {
        session.edit(vec![edit], None, nuzky_session::Expect::default())?;
        session.flush()?;
    }
    let changed = after.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    if let Some(ClipContent::Media { voice_effect, equalizer, room, .. }) = changed.map(|c| &c.content) {
        println!("{}", serde_json::json!({"voiceEffect": voice_effect, "equalizer": equalizer, "room": room}));
    }
    session.disconnect()?;
    Ok(())
}

/// Exports the sound of one clip of `project` by itself, from its start until its room has rung out.
fn export_alone(project: &Project, clip_id: &str, out: &Path) -> Result<()> {
    let mut alone = project.clone();
    for track in &mut alone.tracks {
        track.clips.retain(|c| c.id == clip_id);
        for clip in &mut track.clips {
            (clip.start_us, clip.transition_in) = (0, None);
        }
        if !track.clips.is_empty() {
            (track.kind, track.muted) = (TrackKind::Audio, false);
        }
    }
    let options = ExportOptions { audio_only: true, replace_existing: true, ..ExportOptions::default() };
    nuzky_engine::export::export(&alone, &cache_dir(), out, &options, &AtomicBool::new(false), |_| {})?;
    Ok(())
}

/// Marks an object in one clip in the project file and follows it, or shows the clip as recorded again.
fn cutout(path: &Path, clip_id: &str, rest: &[&str]) -> Result<()> {
    use nuzky_engine::object::{cutout_of, near_us, report, with_mark};
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let project = session.state()?.project;
    let (clip, asset) = nuzky_vision::object::clip_of(&project, clip_id)?;
    let (mut mode, mut at, mut add, mut not) = (None, None, Vec::new(), Vec::new());
    let mut args = rest.iter();
    while let Some(&arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg {
            "keep" | "remove" | "off" => mode = Some(arg),
            "--at" => at = Some((value()?.parse::<f64>().context("--at takes seconds")? * 1e6).round() as i64),
            "--object" | "--not" => {
                let point = value()?.split_once(',').and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
                let point: [f32; 2] = point.with_context(|| format!("{arg} takes a point such as 0.5,0.4"))?;
                if arg == "--object" { &mut add } else { &mut not }.push(point);
            }
            _ => bail!("{USAGE}"),
        }
    }
    let mut cutout = cutout_of(clip).clone();
    if mode == Some("off") {
        cutout = Cutout::None;
    } else {
        if let Some(at) = at {
            install_models(nuzky_vision::models::OBJECT)?;
            let mark = nuzky_vision::object::mark_at((clip, asset), at, (&add, &not), &cache_dir())?;
            cutout = with_mark(&cutout, mark, near_us(asset));
        }
        let Cutout::Object { remove, .. } = &mut cutout else { bail!("Mark the object first with --at and --object") };
        *remove = mode.map_or(*remove, |mode| mode == "remove");
    }
    let edit = serde_json::json!({"type": "updateClip", "clipId": clip_id, "cutout": cutout});
    session.edit(vec![serde_json::from_value(edit)?], None, nuzky_session::Expect::default())?;
    session.flush()?;
    let project = session.state()?.project;
    session.disconnect()?;
    prepare_mattes(&project)?;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let report = clip.and_then(|clip| report(&cache_dir(), &project, clip));
    let seconds = |parts: Vec<(i64, i64)>| -> Vec<[f64; 2]> {
        parts.into_iter().map(|(from, to)| [from as f64 / 1e6, to as f64 / 1e6]).collect()
    };
    let report = report.map(|r| serde_json::json!({"unsure": seconds(r.unsure), "gone": seconds(r.gone)}));
    println!("{}", serde_json::json!({"cutout": cutout, "report": report}));
    Ok(())
}

/// Stabilizes one video clip in the project file, or shows it as recorded again.
fn stabilize(path: &Path, clip_id: &str, rest: &[&str]) -> Result<()> {
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let how = match rest {
        [] | ["smooth"] => Stabilize::Smooth { strength: 0.5 },
        ["--strength", strength] | ["smooth", "--strength", strength] => {
            let strength = strength.parse().context("--strength needs a number from 0 to 1")?;
            ensure!((0.0..=1.0).contains(&strength), "--strength takes a number from 0 to 1");
            Stabilize::Smooth { strength }
        }
        ["tripod"] => Stabilize::Tripod,
        ["off"] => Stabilize::None,
        _ => bail!("{USAGE}"),
    };
    let edit = serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip_id, "stabilize": how}))?;
    session.edit(vec![edit], None, nuzky_session::Expect::default())?;
    session.flush()?;
    let project = session.state()?.project;
    session.disconnect()?;
    prepare_mattes(&project)?;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let result = clip.and_then(|c| nuzky_engine::stabilize::Cameras::new(cache_dir()).result(&project, c));
    println!("{}", serde_json::json!({"stabilize": how, "result": result}));
    Ok(())
}

/// Sets how one clip in the project file moves from one of its keyframes, or from all of them, to the next.
fn curve(path: &Path, clip_id: &str, keyframe: &str, ease: &str) -> Result<()> {
    let ease: Ease = if ease.contains(',') {
        let handles: Vec<f32> =
            ease.split(',').map(|n| n.trim().parse()).collect::<Result<_, _>>().context("A curve is x1,y1,x2,y2")?;
        Ease::Curve(handles.try_into().ok().context("A curve is four numbers: x1,y1,x2,y2")?)
    } else {
        named("curve", Some(&ease), "linear, easeIn, easeOut, smooth or x1,y1,x2,y2", serde_json::from_value)?
    };
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let project = session.state()?.project;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let mut keyframes = clip.with_context(|| format!("Unknown clip {clip_id}"))?.keyframes.clone();
    let moves = keyframes.len().saturating_sub(1);
    ensure!(moves > 0, "The clip needs two keyframes to move between");
    let chosen = if keyframe == "all" {
        0..moves
    } else {
        let number = keyframe.parse().ok().filter(|n| (1..=moves).contains(n));
        let number = number.with_context(|| format!("The keyframe is all or a number from 1 to {moves}"))?;
        number - 1..number
    };
    keyframes[chosen].iter_mut().for_each(|k| k.ease = ease);
    let edit = EditCmd::SetKeyframes { clip_id: clip_id.to_owned(), keyframes: keyframes.clone() };
    session.edit(vec![edit], None, nuzky_session::Expect::default())?;
    session.flush()?;
    session.disconnect()?;
    let eases: Vec<_> = keyframes[..moves].iter().map(|k| k.ease).collect();
    println!("{}", serde_json::json!({"curves": eases}));
    Ok(())
}

/// Prints the masks of a video or image clip in the project file, or gives it others.
fn clip_masks(path: &Path, clip_id: &str, masks: Option<&str>) -> Result<()> {
    let mode = if masks.is_some() { nuzky_session::Mode::Write } else { nuzky_session::Mode::ReadOnly };
    let session = nuzky_session::ProjectSession::open(path, mode, None)
        .with_context(|| format!("Cannot open {}; close it in Nuzky first", path.display()))?;
    let project = session.state()?.project;
    let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let clip = clip.with_context(|| format!("Unknown clip {clip_id}"))?;
    let ClipContent::Media { transform, .. } = &clip.content else { bail!("Only video and image clips have masks") };
    let Some(given) = masks else {
        let shown = clip.keyframes.first().map_or(transform, |k| &k.transform);
        println!("{}", serde_json::json!({"masks": shown.masks.0}));
        return Ok(());
    };
    let masks = match given {
        "off" => Masks::default(),
        json => Masks(serde_json::from_str(&given_text(json)?).context("The masks are a JSON list")?),
    };
    let with = |t: &Transform| Transform { masks: masks.clone(), ..t.clone() };
    let update = serde_json::json!({"type": "updateClip", "clipId": clip_id, "transform": with(transform)});
    let mut edits: Vec<EditCmd> = vec![serde_json::from_value(update)?];
    if !clip.keyframes.is_empty() {
        let keyframes =
            clip.keyframes.iter().map(|k| Keyframe { transform: with(&k.transform), ..k.clone() }).collect();
        edits.push(EditCmd::SetKeyframes { clip_id: clip_id.to_owned(), keyframes });
    }
    session.edit(edits, None, nuzky_session::Expect::default())?;
    session.flush()?;
    session.disconnect()?;
    println!("{}", serde_json::json!({"masks": masks.0}));
    Ok(())
}

/// Enhances one clip in the project file, shows its original again, or only compares one of its pictures.
fn enhance(path: &Path, clip_id: &str, rest: &[&str]) -> Result<()> {
    use nuzky_engine::enhance::{HELPS, enlarged, gain, missing, only};
    let session = open_to_edit(path, nuzky_session::Mode::Write)?;
    let set = |on: bool| serde_json::json!({"type": "updateClip", "clipId": clip_id, "enhance": on});
    let mut after = session.state()?.project;
    let on = !matches!(rest, ["off"]);
    after.apply(serde_json::from_value(set(on))?)?;
    let clip = after.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
    let clip = clip.with_context(|| format!("Unknown clip {clip_id}"))?.clone();
    let ClipContent::Media { asset_id, .. } = &clip.content else {
        bail!("Only video and image clips can be enhanced")
    };
    let asset = after.asset(asset_id).context("Unknown media")?.clone();
    let (w, h) = enlarged((asset.width, asset.height));
    if let ["--compare", secs, before, sharper] = rest {
        for out in [before, sharper] {
            check_render_output(path, Path::new(out))?;
            check_source_path(&after, Path::new(out))?;
        }
        let t = (secs.parse::<f64>()? * 1e6) as i64;
        ensure!(clip.contains(t), "The clip does not show at {secs} s");
        install_models(nuzky_vision::models::ENHANCE)?;
        let at = nuzky_engine::effects::source_time(&clip, t);
        let models = nuzky_analysis::models_dir();
        let made = nuzky_vision::enhance::compare(&asset, at, &cache_dir(), &models, &AtomicBool::new(false))?;
        for (out, picture) in [(before, &made.before), (sharper, &made.after)] {
            std::fs::write(out, nuzky_engine::enhance::png(picture, made.size.0, made.size.1)?)
                .with_context(|| format!("Cannot write {out}"))?;
        }
        let left = missing(&cache_dir(), &only(&after, &[clip_id.to_owned()]));
        let seconds = nuzky_vision::enhance::seconds(&cache_dir(), &left).ceil();
        println!(
            "{}",
            serde_json::json!({"width": w, "height": h, "sharper": made.gain, "helps": made.gain >= HELPS, "seconds": seconds})
        );
        return Ok(());
    }
    ensure!(matches!(rest, [] | ["on"] | ["off"]), "{USAGE}");
    if on && let Some(reason) = nuzky_engine::enhance::unfit_file(&asset) {
        bail!("{reason}");
    }
    session.edit(vec![serde_json::from_value(set(on))?], None, nuzky_session::Expect::default())?;
    session.flush()?;
    session.disconnect()?;
    if !on {
        println!("{}", serde_json::json!({"enhance": false}));
        return Ok(());
    }
    prepare_mattes(&after)?;
    let sharper = gain(&cache_dir(), &after, clip_id);
    println!(
        "{}",
        serde_json::json!({"enhance": true, "width": w, "height": h, "sharper": sharper, "helps": sharper.map(|g| g >= HELPS)})
    );
    Ok(())
}

/// Finds the person in the frames that clips with a background show, follows the objects cut out of clips and measures the eyes clips with eye contact
/// show, downloading the person and face models first, measures the camera's motion of stabilized clips and makes the
/// copies of enhanced ones.
fn prepare_mattes(project: &Project) -> Result<()> {
    let missing = nuzky_engine::matte::missing(&cache_dir(), project);
    let eyes = nuzky_engine::eyes::missing(&cache_dir(), project);
    let motion = nuzky_engine::stabilize::missing(&cache_dir(), project);
    let copies = nuzky_engine::enhance::missing(&cache_dir(), project);
    let objects = nuzky_engine::object::missing(&cache_dir(), project);
    if !objects.is_empty() {
        install_models(nuzky_vision::models::OBJECT)?;
    }
    if missing.is_empty() && objects.is_empty() && eyes.is_empty() && motion.is_empty() && copies.is_empty() {
        return Ok(());
    }
    if !copies.is_empty() {
        install_models(nuzky_vision::models::ENHANCE)?;
    }
    if !missing.is_empty() {
        install_models(nuzky_vision::models::BACKGROUND)?;
    }
    if nuzky_engine::matte::held_unseen(&cache_dir(), project)
        && let Err(error) = install_models(nuzky_vision::models::MASK)
    {
        eprintln!("The person in the 3D scene is drawn without what they hold: {error:#}");
    }
    if !eyes.is_empty() {
        install_models(nuzky_vision::models::EYES)?;
    }
    let what = if !missing.is_empty() || !eyes.is_empty() {
        "Finding the person"
    } else if !objects.is_empty() {
        "Following the object"
    } else if !motion.is_empty() {
        "Measuring the camera's motion"
    } else {
        "Enhancing"
    };
    let seconds: usize =
        missing.iter().chain(&eyes).chain(&motion).chain(&copies).map(|(_, chunks)| chunks.len() * 2).sum();
    let followed = |(asset, tracks): &(_, Vec<_>)| nuzky_engine::object::chunks_left(&cache_dir(), asset, tracks) * 2;
    let seconds = seconds + objects.iter().map(followed).sum::<usize>();
    let (start, cancel, mut shown) = (Instant::now(), AtomicBool::new(false), 0);
    nuzky_vision::matte::prepare(project, &cache_dir(), &nuzky_analysis::models_dir(), &cancel, &mut |done| {
        let pct = (done * 100.0) as u32;
        if pct >= shown + 10 {
            shown = pct;
            eprintln!("{pct}%  {what}");
        }
    })?;
    let took = start.elapsed().as_secs_f64();
    eprintln!(
        "{what} took {took:.1} s for up to {seconds} s of video ({:.1} s per minute)",
        took / seconds as f64 * 60.0
    );
    Ok(())
}

/// Playhead jumps the bench scrubs, spread over the timeline out of order.
const SCRUB_JUMPS: i64 = 20;

/// Average and 95th percentile, sorting the times.
fn summary(times: &mut [f64]) -> (f64, f64) {
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    (avg, times[(times.len() * 95).div_ceil(100).saturating_sub(1)])
}

/// Prints how long each phase of a job took, to stderr.
struct PhaseClock<P> {
    phase: Option<(P, Instant)>,
}

impl<P: PartialEq + Copy + std::fmt::Debug> PhaseClock<P> {
    fn enter(&mut self, phase: P) {
        if self.phase.is_some_and(|(current, _)| current == phase) {
            return;
        }
        self.finish();
        self.phase = Some((phase, Instant::now()));
    }

    fn finish(&mut self) {
        if let Some((phase, since)) = self.phase.take() {
            eprintln!("{phase:?}: {:.2} s", since.elapsed().as_secs_f64());
        }
    }
}

fn render(project: &Project, out: &Path, options: ExportOptions) -> Result<()> {
    prepare_mattes(&nuzky_engine::export::waited_for(project, &options)?)?;
    if !nuzky_engine::stems::missing(&cache_dir(), project).is_empty() {
        install_models(nuzky_vision::models::SEPARATION)?;
    }
    let start = Instant::now();
    let cancel = AtomicBool::new(false);
    let mut last = None;
    let Exported { measured, options, note } = export_again(project, &cache_dir(), out, options, &cancel, |p| {
        let pct = (p.fraction * 100.0) as u32;
        if last.is_none_or(|(phase, at)| phase != p.phase || pct >= at + 10) {
            last = Some((p.phase, pct));
            eprintln!("{pct}%  {} ({}/{} frames)", p.phase.label(), p.frame, p.total_frames);
        }
    })?;
    let encoder = if options.encoder == EncoderChoice::Hardware { "hardware" } else { "software" };
    let codec = if options.hdr { "HEVC HDR" } else { options.codec.label() };
    eprintln!("Exported {} in {:?}: {codec}, {encoder} encoder", out.display(), start.elapsed());
    if let Some(note) = note {
        eprintln!("Warning: {note}");
    }
    if let Some(note) = nuzky_engine::plugin_effects::left_out(project, project, &measured.drawn_without) {
        eprintln!("Warning: {note}");
    }
    warn_effects(project);
    Ok(())
}

pub fn run(mut args: Vec<String>) -> Result<()> {
    nuzky_vision::separate::install(nuzky_analysis::models_dir);
    if let Some(at) = args.iter().position(|arg| arg == "--timeline") {
        ensure!(at + 1 < args.len(), "--timeline needs the name or the id of a timeline");
        let named = args.drain(at..at + 2).nth(1).expect("checked above");
        TIMELINE.set(named).expect("set once");
    }
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["version" | "--version" | "-V"] => println!("nuzky {}", nuzky_engine::format::NUZKY_VERSION),
        ["command", "add"] => println!("{}", command::add()?),
        ["command", "remove"] => println!("{}", command::remove()?),
        ["mcp", ..] => nuzky_mcp::bridge::run_args(&args[1..], cache_dir())?,
        ["plugin-sandbox"] => nuzky_mcp::plugins::sandbox_main()?,
        ["probe", media] => {
            println!("{}", serde_json::to_string_pretty(&probe(Path::new(media), new_id())?)?);
        }
        ["new", out, "--from", draft] => {
            let out = Path::new(out);
            let _lock = nuzky_session::lock_project(out, true)?;
            if out.symlink_metadata().is_ok() {
                bail!("Project already exists: {}", out.display());
            }
            let draft = dunce::canonicalize(draft).with_context(|| format!("Cannot find {draft}"))?;
            let fonts = nuzky_engine::text::TextRenderer::new().font_families();
            let project = nuzky_mcp::import::timeline_file(&draft, &fonts)?;
            nuzky_session::publish_new(out, &project)?;
            for line in project.imported.iter().flat_map(|i| &i.left_out) {
                eprintln!("Not brought over: {line}");
            }
        }
        ["timeline", project, out] => {
            let (project_path, out) = (Path::new(project), Path::new(out));
            let format = nuzky_mcp::editors::Format::of(out).context(
                "The timeline is a .otio, .fcpxml (Final Cut Pro, DaVinci Resolve) or .xml (Premiere Pro) file",
            )?;
            check_render_output(project_path, out)?;
            let project = load(project)?;
            let folder = dunce::canonicalize(project_path)?.parent().map(Path::to_path_buf).unwrap_or_default();
            let exported = nuzky_mcp::editors::export(&project, &folder, format, out, None, false, false)?;
            eprintln!("Wrote {} for {}", out.display(), nuzky_mcp::editors::name(format));
            for captions in &exported.captions {
                eprintln!("Captions: {}", captions.display());
            }
            for line in &exported.left_out {
                eprintln!("Not brought over: {line}");
            }
        }
        ["new", out, media @ ..] => {
            let out = Path::new(out);
            let _lock = nuzky_session::lock_project(out, true)?;
            if out.symlink_metadata().is_ok() {
                bail!("Project already exists: {}", out.display());
            }
            let mut project = Project::new("CLI project");
            for m in media {
                let asset = probe(Path::new(m), new_id())?;
                let id = asset.id.clone();
                project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
                project.apply(EditCmd::AddClip { asset_id: id, start_us: None, track_id: None })?;
            }
            nuzky_session::publish_new(out, &project)?;
        }
        ["frame", project, secs, out, rest @ ..] => {
            check_render_output(Path::new(project), Path::new(out))?;
            let project = load(project)?;
            check_source_path(&project, Path::new(out))?;
            let width: u32 = rest.first().map(|w| w.parse()).transpose()?.unwrap_or(project.canvas.width);
            let (width, height) = frame_size(&project, width)?;
            let t = (secs.parse::<f64>()? * 1e6) as i64;
            prepare_mattes(&nuzky_engine::enhance::around(&project, t))?;
            let mut renderer = Renderer::new()?;
            renderer.use_mattes(cache_dir(), Pending::Fail);
            renderer.wait_for_effects();
            let start = Instant::now();
            let rgba = renderer.render(&project, t, width, height, Wait::Exact, false)?;
            for (clip, why) in nuzky_engine::graphics::issues(&project) {
                eprintln!("graphic {clip}: {why}");
            }
            for name in renderer.skipped_effects() {
                eprintln!("drawn without {name}");
            }
            eprintln!("Rendered {width}x{height} at {secs}s in {:?} on {}", start.elapsed(), renderer.adapter_name());
            write_png(Path::new(out), width, height, &rgba)?;
            warn_effects(&project);
        }
        ["bench", project, rest @ ..] => {
            let project = load(project)?;
            let proxies = rest.contains(&"--proxy");
            let rest: Vec<&str> = rest.iter().copied().filter(|arg| *arg != "--proxy").collect();
            let width: u32 = rest.first().map(|s| s.parse()).transpose()?.unwrap_or(576);
            let seconds: f64 = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(5.0);
            if !seconds.is_finite() || seconds <= 0.0 {
                bail!("Seconds must be positive");
            }
            let (width, height) = frame_size(&project, width)?;
            let fps = project.canvas.fps.max(1) as u64;
            let frames = ((seconds * fps as f64).ceil() as u64).max(1);
            prepare_mattes(&project)?;
            let mut renderer = Renderer::new()?;
            renderer.use_mattes(cache_dir(), Pending::Fail);
            if proxies {
                for asset in project.assets.iter().filter(|a| a.kind == AssetKind::Video) {
                    let source = Path::new(&asset.path);
                    if proxy::wanted(source)? {
                        let start = Instant::now();
                        proxy::ensure_proxy(&cache_dir(), source, |_| Ok(()))?;
                        eprintln!("Proxy of {} ready in {:.1} s", asset.name, start.elapsed().as_secs_f64());
                    }
                }
                renderer.use_proxies(cache_dir());
            }
            renderer.render(&project, 0, width, height, Wait::Exact, true)?;
            let clock = Instant::now();
            let mut times = Vec::with_capacity(frames as usize);
            for i in 0..frames {
                let deadline = clock + std::time::Duration::from_secs_f64(i as f64 / fps as f64);
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                let now = Instant::now();
                renderer.render(&project, (i * 1_000_000 / fps) as i64, width, height, Wait::Ready, true)?;
                times.push(now.elapsed().as_secs_f64() * 1000.0);
            }
            let (avg, p95) = summary(&mut times);
            let text = renderer.text_stats();
            println!(
                "{}: {width}x{height}, {frames} frames, avg {avg:.2} ms, p95 {p95:.2} ms, {} late layers, text laid out {} times and painted {} times",
                renderer.adapter_name(),
                renderer.late_layers,
                text.layouts,
                text.paints
            );
            // Scrubbing: the paused preview waits for the exact frame wherever the playhead lands.
            let mut jumps = Vec::with_capacity(SCRUB_JUMPS as usize);
            for i in 0..SCRUB_JUMPS {
                let t = project.duration_us() * ((i * 7) % SCRUB_JUMPS) / SCRUB_JUMPS + 12_345;
                let now = Instant::now();
                renderer.render(&project, t.min(project.duration_us() - 1), width, height, Wait::Exact, false)?;
                jumps.push(now.elapsed().as_secs_f64() * 1000.0);
            }
            let (avg, p95) = summary(&mut jumps);
            println!("scrub: {SCRUB_JUMPS} jumps, avg {avg:.2} ms, p95 {p95:.2} ms");
        }
        ["render", project, out, rest @ ..] => {
            let all = rest.contains(&"--all-timelines");
            ensure!(!all || TIMELINE.get().is_none(), "Give --timeline or --all-timelines, not both");
            let rest: Vec<&str> = rest.iter().copied().filter(|arg| *arg != "--all-timelines").collect();
            let renders = renders(project, out, all)?;
            for (_, out) in &renders {
                check_render_output(Path::new(project), out)?;
            }
            for (project, out) in &renders {
                render(project, out, render_options(&rest)?)?;
            }
        }
        ["vision-models"] => install_models(&[nuzky_vision::models::BACKGROUND, nuzky_vision::models::ALL].concat())?,
        ["vision-models", "separation"] => install_models(nuzky_vision::models::SEPARATION)?,
        ["vision-models", "object"] => install_models(nuzky_vision::models::OBJECT)?,
        ["vision-models", "enhance"] => install_models(nuzky_vision::models::ENHANCE)?,
        ["split-voice", project, clips @ ..] => split_voice(Path::new(project), clips)?,
        ["speech-models"] => println!("{}", serde_json::to_string_pretty(&nuzky_mcp::speech_models::list("auto")?)?),
        ["speech-models", "download", model] => download_speech_model(model, "auto")?,
        ["speech-models", "download", model, language] => download_speech_model(model, language)?,
        ["speech-models", "remove", model] => nuzky_mcp::speech_models::remove(model)?,
        ["speech-models", language] => {
            println!("{}", serde_json::to_string_pretty(&nuzky_mcp::speech_models::list(language)?)?)
        }
        ["voices"] => println!("{}", serde_json::to_string_pretty(&nuzky_mcp::read_aloud::list())?),
        ["voices", "download", voice] => download_voice(voice, false)?,
        ["voices", "download", voice, "--agree-to-terms"] => download_voice(voice, true)?,
        ["read-aloud", project, text, rest @ ..] => read_aloud(Path::new(project), text, rest)?,
        ["vision-models", "scene"] => install_models(nuzky_vision::models::SCENE)?,
        ["thumbnail-frames", project, rest @ ..] => {
            let format = match rest {
                [] => None,
                ["--format", "9:16"] => Some(nuzky_vision::Format::Vertical),
                ["--format", "16:9"] => Some(nuzky_vision::Format::Wide),
                _ => bail!("{USAGE}"),
            };
            // Which frame suits a cover does not depend on what is behind the person.
            let project = nuzky_engine::matte::without_backgrounds(&load(project)?);
            install_models(nuzky_vision::models::FRAMES)?;
            let (start, cancel) = (Instant::now(), AtomicBool::new(false));
            let mut clock = PhaseClock { phase: None };
            let candidates = nuzky_vision::thumbnail_frames(
                &project,
                &nuzky_analysis::models_dir(),
                format,
                &cancel,
                &mut |phase, _| clock.enter(phase),
            )?;
            clock.finish();
            eprintln!("{} candidates in {:.2} s", candidates.len(), start.elapsed().as_secs_f64());
            println!("{}", serde_json::to_string_pretty(&candidates)?);
        }
        ["mask", project, secs, out] => {
            check_render_output(Path::new(project), Path::new(out))?;
            let project = load(project)?;
            check_source_path(&project, Path::new(out))?;
            install_models(nuzky_vision::models::MASK)?;
            let t = (secs.parse::<f64>()? * 1e6) as i64;
            prepare_mattes(&nuzky_engine::enhance::around(&project, t))?;
            let (start, cancel) = (Instant::now(), AtomicBool::new(false));
            let mut clock = PhaseClock { phase: None };
            let mask = nuzky_vision::segment_subject(
                &project,
                t,
                &nuzky_analysis::models_dir(),
                &cache_dir(),
                &cancel,
                &mut |phase| clock.enter(phase),
            )?;
            clock.finish();
            eprintln!("Mask in {:.2} s{}", start.elapsed().as_secs_f64(), if mask.cached { " (cached)" } else { "" });
            let bytes = std::fs::read(&mask.path).context("Reading the cached mask")?;
            // Renaming over the destination leaves a hard-linked source file untouched.
            let out = Path::new(out);
            let tmp = out.with_file_name(format!(".nuzky-mask-{}.png", new_id()));
            let written = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, out));
            if written.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            written.with_context(|| format!("Cannot write {}", out.display()))?;
            println!("{}", serde_json::to_string_pretty(&mask)?);
        }
        ["thumbnail", project, format, out] => {
            let format: ThumbnailFormat = serde_json::from_value(serde_json::json!(format))
                .context("The format is cover_9x16 or youtube_16x9")?;
            let kind = ImageKind::of(Path::new(out)).context("The output must end in .png, .jpg or .jpeg")?;
            check_render_output(Path::new(project), Path::new(out))?;
            let project = load(project)?;
            check_source_path(&project, Path::new(out))?;
            let thumbnail = project.thumbnail(format).context("The project has no thumbnail in this format")?;
            if thumbnail.image.is_none() {
                prepare_mattes(&nuzky_engine::enhance::around(&project, thumbnail.time_us))?;
            }
            let mut renderer = Renderer::new()?;
            renderer.use_mattes(cache_dir(), Pending::Fail);
            renderer.wait_for_effects();
            let frame = renderer.thumbnail_frame(&project, thumbnail)?;
            let cancel = AtomicBool::new(false);
            let mask = if thumbnail.needs_mask() {
                install_models(nuzky_vision::models::MASK)?;
                let mut clock = PhaseClock { phase: None };
                let size = (frame.width, frame.height);
                let models = nuzky_analysis::models_dir();
                let (alpha, _) =
                    nuzky_vision::subject_alpha(&frame.data, size, &models, &cache_dir(), &cancel, &mut |phase| {
                        clock.enter(phase)
                    })?;
                clock.finish();
                Some(alpha)
            } else {
                None
            };
            let rendered = renderer.render_thumbnail(&project, thumbnail, &frame, mask.as_deref(), format.size().0)?;
            let bytes = nuzky_engine::thumbnail::encode(&rendered, kind)?;
            // The output path was typed on purpose, as with any command-line tool.
            nuzky_engine::thumbnail::save(Path::new(out), &bytes, true, &cancel)?;
            if let Some(note) = nuzky_engine::thumbnail::left_out(&project, thumbnail, renderer.effects_drawn_without())
            {
                eprintln!("Warning: {note}");
            }
            let texts: Vec<_> = thumbnail
                .texts
                .iter()
                .zip(&rendered.hidden)
                .map(|(t, hidden)| serde_json::json!({"text": t.text, "behind": t.behind, "hidden": hidden}))
                .collect();
            let result = serde_json::json!({"width": rendered.width, "height": rendered.height, "bytes": bytes.len(), "texts": texts});
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        ["chroma-key", project, clip, rest @ ..] => chroma_key(Path::new(project), clip, rest)?,
        ["sound-effects", project, clip, rest @ ..] => sound_effects(Path::new(project), clip, rest)?,
        ["cutout", project, clip, rest @ ..] => cutout(Path::new(project), clip, rest)?,
        ["stabilize", project, clip, rest @ ..] => stabilize(Path::new(project), clip, rest)?,
        ["clip-masks", project, clip] => clip_masks(Path::new(project), clip, None)?,
        ["clip-masks", project, clip, masks] => clip_masks(Path::new(project), clip, Some(masks))?,
        ["curve", project, clip, keyframe, ease] => curve(Path::new(project), clip, keyframe, ease)?,
        ["enhance", project, clip, rest @ ..] => enhance(Path::new(project), clip, rest)?,
        ["timelines", project, rest @ ..] => timelines(Path::new(project), rest)?,
        ["gallery", rest @ ..] => gallery::run(rest)?,
        ["style", ..] => style::run(&args[1..], &cache_dir())?,
        ["template", ..] => template::run(&args[1..], &cache_dir())?,
        _ => bail!("{USAGE}{}{}\n{}", gallery::USAGE, style::USAGE, template::USAGE),
    }
    Ok(())
}
